//! Pratt expression parser and type-expression parser for `.spesh`.

use crate::ast::*;
use crate::diag::ShaderError;
use crate::lex::TokenKind;
use crate::parse::Parser;

impl<'a> Parser<'a> {
    pub(crate) fn parse_type_expr(&mut self) -> Result<TypeExpr, ShaderError> {
        let span = self.cur().span.clone();
        if self.eat(&TokenKind::LBracket) {
            self.enter_depth()?;
            let res = (|| {
                let elem = Box::new(self.parse_type_expr()?);
                let len = if self.eat(&TokenKind::Semi) {
                    Some(Box::new(self.parse_expr(0)?))
                } else {
                    None
                };
                self.expect(&TokenKind::RBracket, "`]` to close array type")?;
                Ok(TypeExpr { kind: TypeExprKind::Array { elem, len }, span })
            })();
            self.leave_depth();
            res
        } else {
            let (name, nspan) = self.expect_ident("type name")?;
            Ok(TypeExpr { kind: TypeExprKind::Named(name), span: nspan })
        }
    }

    pub(crate) fn parse_expr(&mut self, min_bp: u8) -> Result<Expr, ShaderError> {
        self.parse_expr_inner(min_bp, true)
    }

    pub(crate) fn parse_expr_no_struct(&mut self) -> Result<Expr, ShaderError> {
        self.parse_expr_inner(0, false)
    }

    fn parse_expr_inner(&mut self, min_bp: u8, allow_struct: bool) -> Result<Expr, ShaderError> {
        self.enter_depth()?;
        let res = (|| {
            let mut lhs = self.parse_prefix(allow_struct)?;
            loop {
                // Postfix `as Type` cast (high precedence, right below unary/postfix calls)
                if matches!(self.cur().kind, TokenKind::As) && 23 >= min_bp {
                    let span = self.bump().span.clone();
                    let ty = self.parse_type_expr()?;
                    lhs = Expr { kind: ExprKind::Cast { expr: Box::new(lhs), ty }, span };
                    continue;
                }
                let Some((l_bp, r_bp, op)) = self.infix_op() else {
                    break;
                };
                if l_bp < min_bp {
                    break;
                }
                let span = self.bump().span.clone();
                let rhs = self.parse_expr_inner(r_bp, allow_struct)?;
                lhs = Expr { kind: ExprKind::Binary { op, lhs: Box::new(lhs), rhs: Box::new(rhs) }, span };
            }
            Ok(lhs)
        })();
        self.leave_depth();
        res
    }

    fn infix_op(&self) -> Option<(u8, u8, BinOp)> {
        Some(match self.cur().kind {
            TokenKind::PipePipe => (3, 4, BinOp::Or),
            TokenKind::AmpAmp => (5, 6, BinOp::And),
            TokenKind::EqEq => (7, 8, BinOp::Eq),
            TokenKind::BangEq => (7, 8, BinOp::Ne),
            TokenKind::Lt => (9, 10, BinOp::Lt),
            TokenKind::LtEq => (9, 10, BinOp::Le),
            TokenKind::Gt => (9, 10, BinOp::Gt),
            TokenKind::GtEq => (9, 10, BinOp::Ge),
            TokenKind::Pipe => (11, 12, BinOp::BitOr),
            TokenKind::Caret => (13, 14, BinOp::BitXor),
            TokenKind::Amp => (15, 16, BinOp::BitAnd),
            TokenKind::Shl => (17, 18, BinOp::Shl),
            TokenKind::Shr => (17, 18, BinOp::Shr),
            TokenKind::Plus => (19, 20, BinOp::Add),
            TokenKind::Minus => (19, 20, BinOp::Sub),
            TokenKind::Star => (21, 22, BinOp::Mul),
            TokenKind::Slash => (21, 22, BinOp::Div),
            TokenKind::Percent => (21, 22, BinOp::Rem),
            _ => return None,
        })
    }

    fn parse_prefix(&mut self, allow_struct: bool) -> Result<Expr, ShaderError> {
        let span = self.cur().span.clone();
        let mut expr = match &self.cur().kind {
            TokenKind::Minus | TokenKind::Bang | TokenKind::Tilde => {
                let op = match self.cur().kind {
                    TokenKind::Minus => UnOp::Neg,
                    TokenKind::Bang => UnOp::Not,
                    _ => UnOp::BitNot,
                };
                self.bump();
                self.enter_depth()?;
                let inner = self.parse_prefix(allow_struct);
                self.leave_depth();
                return Ok(Expr { kind: ExprKind::Unary { op, expr: Box::new(inner?) }, span });
            }
            TokenKind::True => {
                self.bump();
                Expr { kind: ExprKind::Bool(true), span }
            }
            TokenKind::False => {
                self.bump();
                Expr { kind: ExprKind::Bool(false), span }
            }
            TokenKind::IntLit(v) => {
                let v = *v;
                self.bump();
                Expr { kind: ExprKind::Int(v), span }
            }
            TokenKind::UintLit(v) => {
                let v = *v;
                self.bump();
                Expr { kind: ExprKind::Uint(v), span }
            }
            TokenKind::FloatLit(v) => {
                let v = *v;
                self.bump();
                Expr { kind: ExprKind::Float(v), span }
            }
            TokenKind::LParen => {
                self.bump();
                let inner = self.parse_expr(0)?;
                self.expect(&TokenKind::RParen, "`)`")?;
                inner
            }
            TokenKind::LBracket => {
                self.bump();
                if self.eat(&TokenKind::RBracket) {
                    Expr { kind: ExprKind::ArrayLit(Vec::new()), span }
                } else {
                    let first = self.parse_expr(0)?;
                    if self.eat(&TokenKind::Semi) {
                        let len = self.parse_expr(0)?;
                        self.expect(&TokenKind::RBracket, "`]` after array repeat")?;
                        Expr { kind: ExprKind::ArrayRepeat { elem: Box::new(first), len: Box::new(len) }, span }
                    } else {
                        let mut elems = vec![first];
                        while self.eat(&TokenKind::Comma) {
                            if self.at(&TokenKind::RBracket) {
                                break;
                            }
                            elems.push(self.parse_expr(0)?);
                        }
                        self.expect(&TokenKind::RBracket, "`]` after array literal")?;
                        Expr { kind: ExprKind::ArrayLit(elems), span }
                    }
                }
            }
            TokenKind::If => self.parse_if_expr()?,
            TokenKind::Ident(s) => {
                let name = s.clone();
                self.bump();
                if self.eat(&TokenKind::ColonColon) {
                    let (member, _) = self.expect_ident("associated item name after `::`")?;
                    Expr { kind: ExprKind::Path { base: name, member }, span }
                } else if allow_struct && self.at(&TokenKind::LBrace) && self.looks_like_struct_lit() {
                    self.bump(); // `{`
                    let mut fields = Vec::new();
                    while !self.at(&TokenKind::RBrace) {
                        let (fname, fspan) = self.expect_ident("struct field name")?;
                        let val = if self.eat(&TokenKind::Colon) {
                            self.parse_expr(0)?
                        } else {
                            // Shorthand `Name { x, y }`
                            Expr { kind: ExprKind::Ident(fname.clone()), span: fspan }
                        };
                        fields.push((fname, val));
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                    }
                    self.expect(&TokenKind::RBrace, "`}` to close struct literal")?;
                    Expr { kind: ExprKind::StructLit { name, fields }, span }
                } else {
                    Expr { kind: ExprKind::Ident(name), span }
                }
            }
            other => return Err(self.err(format!("expected expression, found {other:?}"))),
        };

        // Postfix chain: calls `(...)`, field/swizzle `.name`, indexing `[i]`
        loop {
            let pspan = self.cur().span.clone();
            if self.eat(&TokenKind::LParen) {
                let mut args = Vec::new();
                while !self.at(&TokenKind::RParen) {
                    let aspan = self.cur().span.clone();
                    let is_mut = if self.eat(&TokenKind::Amp) {
                        self.expect(&TokenKind::Mut, "`mut` after `&` in call argument")?;
                        true
                    } else {
                        false
                    };
                    let aexpr = self.parse_expr(0)?;
                    args.push(CallArg { is_mut, expr: aexpr, span: aspan });
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
                self.expect(&TokenKind::RParen, "`)` after call arguments")?;
                expr = Expr { kind: ExprKind::Call { callee: Box::new(expr), args }, span: pspan };
            } else if self.eat(&TokenKind::Dot) {
                let (name, _) = self.expect_ident("field or swizzle name after `.`")?;
                expr = Expr { kind: ExprKind::Field { base: Box::new(expr), name }, span: pspan };
            } else if self.eat(&TokenKind::LBracket) {
                let index = self.parse_expr(0)?;
                self.expect(&TokenKind::RBracket, "`]` after index")?;
                expr = Expr { kind: ExprKind::Index { base: Box::new(expr), index: Box::new(index) }, span: pspan };
            } else {
                break;
            }
        }
        Ok(expr)
    }

    /// Disambiguates `StructName { field: expr }` vs `ident { ... }` in non-struct positions.
    fn looks_like_struct_lit(&self) -> bool {
        // `{` is at offset 0. Check `{ }` or `{ ident :` or `{ ident ,` or `{ ident }`.
        matches!(
            (&self.peek(1).kind, &self.peek(2).kind),
            (TokenKind::RBrace, _) | (TokenKind::Ident(_), TokenKind::Colon | TokenKind::Comma | TokenKind::RBrace)
        )
    }

    fn parse_if_expr(&mut self) -> Result<Expr, ShaderError> {
        self.enter_depth()?;
        let res = (|| {
            let span = self.bump().span.clone(); // `if`
            let cond = Box::new(self.parse_expr_no_struct()?);
            let then_br = self.parse_block()?;
            self.expect(&TokenKind::Else, "`else` in `if` expression")?;
            let else_br = if matches!(self.cur().kind, TokenKind::If) {
                let nested = self.parse_if_expr()?;
                let nspan = nested.span.clone();
                Block { stmts: Vec::new(), tail: Some(Box::new(nested)), span: nspan }
            } else {
                self.parse_block()?
            };
            Ok(Expr { kind: ExprKind::IfExpr { cond, then_br, else_br }, span })
        })();
        self.leave_depth();
        res
    }
}
