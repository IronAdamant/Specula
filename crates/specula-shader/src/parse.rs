//! Recursive-descent parser for `.spesh` modules, attributes, items, and statements.

use crate::ast::*;
use crate::diag::{Diagnostic, ErrorCode, ShaderError, Span};
use crate::lex::{Token, TokenKind};

pub(crate) const MAX_PARSE_DEPTH: u32 = 96;

/// Parses a lexed token stream into an AST [`Module`].
pub fn parse(file: &str, tokens: &[Token]) -> Result<Module, ShaderError> {
    if tokens.is_empty() {
        return Ok(Module { file: file.to_owned(), items: Vec::new() });
    }
    let eof = Token { kind: TokenKind::Eof, span: Span::synthetic(file) };
    let mut p = Parser { file: file.to_owned(), tokens, pos: 0, depth: 0, eof };
    p.parse_module()
}

pub(crate) struct Parser<'a> {
    pub(crate) file: String,
    pub(crate) tokens: &'a [Token],
    pub(crate) pos: usize,
    pub(crate) depth: u32,
    pub(crate) eof: Token,
}

impl<'a> Parser<'a> {
    pub(crate) fn cur(&self) -> &Token {
        self.tokens.get(self.pos).unwrap_or(&self.eof)
    }

    pub(crate) fn peek(&self, offset: usize) -> &Token {
        self.tokens.get(self.pos + offset).unwrap_or(&self.eof)
    }

    pub(crate) fn bump(&mut self) -> Token {
        let t = self.cur().clone();
        if !matches!(t.kind, TokenKind::Eof) {
            self.pos += 1;
        }
        t
    }

    pub(crate) fn at(&self, kind: &TokenKind) -> bool {
        &self.cur().kind == kind
    }

    pub(crate) fn eat(&mut self, kind: &TokenKind) -> bool {
        if self.at(kind) {
            self.bump();
            true
        } else {
            false
        }
    }

    pub(crate) fn expect(&mut self, kind: &TokenKind, what: &str) -> Result<Span, ShaderError> {
        if self.at(kind) {
            Ok(self.bump().span.clone())
        } else {
            Err(self.err(format!("expected {what}, found {:?}", self.cur().kind)))
        }
    }

    pub(crate) fn expect_ident(&mut self, what: &str) -> Result<(String, Span), ShaderError> {
        match &self.cur().kind {
            TokenKind::Ident(s) => {
                let name = s.clone();
                let span = self.bump().span.clone();
                Ok((name, span))
            }
            other => Err(self.err(format!("expected {what}, found {other:?}"))),
        }
    }

    pub(crate) fn expect_u32_lit(&mut self, what: &str) -> Result<u32, ShaderError> {
        match self.cur().kind {
            TokenKind::IntLit(v) if v >= 0 && v <= u32::MAX as i64 => {
                self.bump();
                Ok(v as u32)
            }
            TokenKind::UintLit(v) if v <= u32::MAX as u64 => {
                self.bump();
                Ok(v as u32)
            }
            _ => Err(self.err(format!("expected non-negative integer for {what}"))),
        }
    }

    pub(crate) fn err(&self, msg: impl Into<String>) -> ShaderError {
        ShaderError::single(Diagnostic::new(ErrorCode::Parse, self.cur().span.clone(), msg))
    }

    pub(crate) fn err_at(&self, span: Span, msg: impl Into<String>) -> ShaderError {
        ShaderError::single(Diagnostic::new(ErrorCode::Parse, span, msg))
    }

    pub(crate) fn enter_depth(&mut self) -> Result<(), ShaderError> {
        self.depth += 1;
        if self.depth > MAX_PARSE_DEPTH {
            return Err(ShaderError::single(Diagnostic::new(
                ErrorCode::LimitExceeded,
                self.cur().span.clone(),
                format!("expression/block nesting exceeds {MAX_PARSE_DEPTH}"),
            )));
        }
        Ok(())
    }

    pub(crate) fn leave_depth(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    fn parse_module(&mut self) -> Result<Module, ShaderError> {
        let mut items = Vec::new();
        while !matches!(self.cur().kind, TokenKind::Eof) {
            items.push(self.parse_item()?);
        }
        Ok(Module { file: self.file.clone(), items })
    }

    pub(crate) fn parse_attrs(&mut self) -> Result<Vec<Attr>, ShaderError> {
        let mut attrs = Vec::new();
        while self.at(&TokenKind::Hash) {
            let start = self.bump().span.clone();
            self.expect(&TokenKind::LBracket, "`[` after `#`")?;
            let (name, _) = if matches!(self.cur().kind, TokenKind::In) {
                let sp = self.bump().span.clone();
                ("in".to_owned(), sp)
            } else {
                self.expect_ident("attribute name")?
            };
            let kind = match name.as_str() {
                "cfg" => {
                    self.expect(&TokenKind::LParen, "`(` after `cfg`")?;
                    let expr = self.parse_cfg_expr()?;
                    self.expect(&TokenKind::RParen, "`)` after cfg expression")?;
                    AttrKind::Cfg(expr)
                }
                "stage" => {
                    self.expect(&TokenKind::LParen, "`(` after `stage`")?;
                    let (st, st_span) = self.expect_ident("stage kind (`vertex` or `fragment`)")?;
                    let kind = match st.as_str() {
                        "vertex" => StageKind::Vertex,
                        "fragment" => StageKind::Fragment,
                        _ => return Err(self.err_at(st_span, format!("unknown stage `{st}`; expected `vertex` or `fragment`"))),
                    };
                    let mut early_depth = false;
                    while self.eat(&TokenKind::Comma) {
                        if self.at(&TokenKind::RParen) {
                            break;
                        }
                        let (opt, opt_span) = self.expect_ident("stage option")?;
                        if opt == "early_depth" && kind == StageKind::Fragment {
                            early_depth = true;
                        } else {
                            return Err(self.err_at(opt_span, format!("invalid stage option `{opt}`")));
                        }
                    }
                    self.expect(&TokenKind::RParen, "`)` after stage attribute")?;
                    AttrKind::Stage { kind, early_depth }
                }
                "shader" => {
                    self.expect(&TokenKind::LParen, "`(` after `shader`")?;
                    let (k, ks) = self.expect_ident("custom shader kind (`surface` or `post`)")?;
                    let ck = match k.as_str() {
                        "surface" => CustomShaderKind::Surface,
                        "post" => CustomShaderKind::Post,
                        _ => return Err(self.err_at(ks, format!("unknown custom shader kind `{k}`; expected `surface` or `post`"))),
                    };
                    self.expect(&TokenKind::RParen, "`)` after shader attribute")?;
                    AttrKind::Shader(ck)
                }
                "buffer" => {
                    let mut readonly = false;
                    let mut align = 16u32;
                    if self.eat(&TokenKind::LParen) {
                        while !self.at(&TokenKind::RParen) {
                            let (opt, opt_span) = self.expect_ident("buffer option (`readonly` or `align`)")?;
                            match opt.as_str() {
                                "readonly" => readonly = true,
                                "align" => {
                                    self.expect(&TokenKind::Eq, "`=` after `align`")?;
                                    align = self.expect_u32_lit("buffer alignment")?;
                                    if !matches!(align, 4 | 8 | 16) {
                                        return Err(self.err_at(opt_span, format!("buffer alignment must be 4, 8, or 16 (got {align})")));
                                    }
                                }
                                _ => return Err(self.err_at(opt_span, format!("unknown buffer option `{opt}`"))),
                            }
                            if !self.eat(&TokenKind::Comma) {
                                break;
                            }
                        }
                        self.expect(&TokenKind::RParen, "`)` after buffer attribute")?;
                    }
                    AttrKind::Buffer { readonly, align }
                }
                "push" => AttrKind::Push,
                "spec" => {
                    self.expect(&TokenKind::LParen, "`(` after `spec`")?;
                    let id = self.expect_u32_lit("specialization constant id")?;
                    self.expect(&TokenKind::RParen, "`)` after spec id")?;
                    AttrKind::Spec(id)
                }
                "binding" => {
                    self.expect(&TokenKind::LParen, "`(` after `binding`")?;
                    let set = self.expect_u32_lit("descriptor set")?;
                    self.expect(&TokenKind::Comma, "`,` between set and binding")?;
                    let binding = self.expect_u32_lit("descriptor binding")?;
                    self.expect(&TokenKind::RParen, "`)` after binding")?;
                    AttrKind::Binding { set, binding }
                }
                "in" => {
                    self.expect(&TokenKind::LParen, "`(` after `in`")?;
                    let loc = self.expect_u32_lit("input location")?;
                    self.expect(&TokenKind::RParen, "`)` after input location")?;
                    AttrKind::In(loc)
                }
                "out" => {
                    self.expect(&TokenKind::LParen, "`(` after `out`")?;
                    let loc = self.expect_u32_lit("output location")?;
                    self.expect(&TokenKind::RParen, "`)` after output location")?;
                    AttrKind::Out(loc)
                }
                "flat" => AttrKind::Flat,
                "unroll" => AttrKind::Unroll,
                "dont_unroll" => AttrKind::DontUnroll,
                _ => return Err(self.err_at(start, format!("unknown attribute `#[{name}]`"))),
            };
            self.expect(&TokenKind::RBracket, "`]` to close attribute")?;
            attrs.push(Attr { kind, span: start });
        }
        Ok(attrs)
    }

    fn parse_cfg_expr(&mut self) -> Result<CfgExpr, ShaderError> {
        self.enter_depth()?;
        let res = (|| {
            let (name, _) = self.expect_ident("cfg predicate")?;
            if self.eat(&TokenKind::LParen) {
                let expr = match name.as_str() {
                    "not" => {
                        let inner = self.parse_cfg_expr()?;
                        CfgExpr::Not(Box::new(inner))
                    }
                    "all" | "any" => {
                        let mut list = Vec::new();
                        while !self.at(&TokenKind::RParen) {
                            list.push(self.parse_cfg_expr()?);
                            if !self.eat(&TokenKind::Comma) {
                                break;
                            }
                        }
                        if name == "all" { CfgExpr::All(list) } else { CfgExpr::Any(list) }
                    }
                    _ => return Err(self.err(format!("unknown cfg combinator `{name}`"))),
                };
                self.expect(&TokenKind::RParen, "`)` after cfg combinator")?;
                Ok(expr)
            } else {
                Ok(CfgExpr::Flag(name))
            }
        })();
        self.leave_depth();
        res
    }

    fn split_cfgs(attrs: Vec<Attr>) -> (Vec<CfgExpr>, Vec<Attr>) {
        let mut cfgs = Vec::new();
        let mut rest = Vec::new();
        for a in attrs {
            if let AttrKind::Cfg(c) = a.kind {
                cfgs.push(c);
            } else {
                rest.push(a);
            }
        }
        (cfgs, rest)
    }

    fn parse_item(&mut self) -> Result<Item, ShaderError> {
        let attrs = self.parse_attrs()?;
        let span = self.cur().span.clone();
        let (cfgs, attrs) = Self::split_cfgs(attrs);

        // Check for `#[in(N)]` / `#[out(N)]` stage I/O variable declarations
        let mut io_in = None;
        let mut io_out = None;
        let mut flat = false;
        let mut buffer_attr = None;
        let mut is_push = false;
        let mut spec_id = None;
        let mut binding_attr = None;
        let mut stage_attr = None;
        let mut custom_attr = None;

        for a in &attrs {
            match a.kind {
                AttrKind::In(l) => io_in = Some(l),
                AttrKind::Out(l) => io_out = Some(l),
                AttrKind::Flat => flat = true,
                AttrKind::Buffer { readonly, align } => buffer_attr = Some((readonly, align)),
                AttrKind::Push => is_push = true,
                AttrKind::Spec(id) => spec_id = Some(id),
                AttrKind::Binding { set, binding } => binding_attr = Some((set, binding)),
                AttrKind::Stage { kind, early_depth } => stage_attr = Some((kind, early_depth)),
                AttrKind::Shader(ck) => custom_attr = Some(ck),
                AttrKind::Unroll | AttrKind::DontUnroll | AttrKind::Cfg(_) => {
                    return Err(self.err_at(a.span.clone(), "loop attribute cannot be placed on a top-level item"));
                }
            }
        }

        if io_in.is_some() || io_out.is_some() {
            if io_in.is_some() && io_out.is_some() {
                return Err(self.err_at(span, "stage I/O variable cannot have both `#[in]` and `#[out]`"));
            }
            let (name, nspan) = self.expect_ident("stage I/O variable name")?;
            self.expect(&TokenKind::Colon, "`:` after stage I/O variable name")?;
            let ty = self.parse_type_expr()?;
            self.expect(&TokenKind::Semi, "`;` after stage I/O variable")?;
            let (is_input, location) = match (io_in, io_out) {
                (Some(l), None) => (true, l),
                (None, Some(l)) => (false, l),
                _ => unreachable!(),
            };
            return Ok(Item {
                cfgs,
                kind: ItemKind::Io(IoVar { name, is_input, location, flat, ty, span: nspan }),
                span,
            });
        }

        let kind = match &self.cur().kind {
            TokenKind::Feature => {
                self.bump();
                let (name, _) = self.expect_ident("feature flag name")?;
                self.expect(&TokenKind::Semi, "`;` after feature declaration")?;
                ItemKind::Feature(name)
            }
            TokenKind::Use => {
                self.bump();
                let (module, _) = self.expect_ident("module name")?;
                self.expect(&TokenKind::ColonColon, "`::` in use declaration")?;
                let items = if self.eat(&TokenKind::Star) {
                    UseItems::All
                } else if self.eat(&TokenKind::LBrace) {
                    let mut names = Vec::new();
                    while !self.at(&TokenKind::RBrace) {
                        let (n, _) = self.expect_ident("imported item name")?;
                        names.push(n);
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                    }
                    self.expect(&TokenKind::RBrace, "`}` in use list")?;
                    UseItems::Named(names)
                } else {
                    let (n, _) = self.expect_ident("imported item name")?;
                    UseItems::Named(vec![n])
                };
                self.expect(&TokenKind::Semi, "`;` after use declaration")?;
                ItemKind::Use(UseDecl { module, items })
            }
            TokenKind::Struct => {
                self.bump();
                let (name, nspan) = self.expect_ident("struct name")?;
                let fields = self.parse_fields()?;
                if let Some((readonly, align)) = buffer_attr {
                    ItemKind::Buffer(BufferDef { name, readonly, align, fields, span: nspan })
                } else if is_push {
                    ItemKind::Push(PushDef { name, fields, span: nspan })
                } else {
                    ItemKind::Struct(StructDef { name, fields, span: nspan })
                }
            }
            TokenKind::Uniform => {
                self.bump();
                let (set, binding) = binding_attr.ok_or_else(|| {
                    self.err_at(span.clone(), "`uniform` declaration requires `#[binding(set, binding)]`")
                })?;
                let (name, nspan) = self.expect_ident("uniform name")?;
                self.expect(&TokenKind::Colon, "`:` after uniform name")?;
                let ty = self.parse_type_expr()?;
                self.expect(&TokenKind::Semi, "`;` after uniform declaration")?;
                ItemKind::Binding(BindingDef { name, set, binding, ty, span: nspan })
            }
            TokenKind::Const => {
                self.bump();
                let (name, nspan) = self.expect_ident("constant name")?;
                self.expect(&TokenKind::Colon, "`:` after constant name")?;
                let ty = self.parse_type_expr()?;
                self.expect(&TokenKind::Eq, "`=` in constant declaration")?;
                let value = self.parse_expr(0)?;
                self.expect(&TokenKind::Semi, "`;` after constant declaration")?;
                ItemKind::Const(ConstDef { name, spec_id, ty, value, span: nspan })
            }
            TokenKind::Fn => {
                self.bump();
                let (name, nspan) = self.expect_ident("function name")?;
                self.expect(&TokenKind::LParen, "`(` after function name")?;
                let mut params = Vec::new();
                while !self.at(&TokenKind::RParen) {
                    let pattrs = self.parse_attrs()?;
                    let (pcfgs, prest) = Self::split_cfgs(pattrs);
                    if !prest.is_empty() {
                        return Err(self.err_at(prest[0].span.clone(), "only `#[cfg(...)]` is allowed on parameters"));
                    }
                    let (pname, pspan) = self.expect_ident("parameter name")?;
                    self.expect(&TokenKind::Colon, "`:` after parameter name")?;
                    let is_mut = if self.eat(&TokenKind::Amp) {
                        self.expect(&TokenKind::Mut, "`mut` after `&` in parameter type")?;
                        true
                    } else {
                        false
                    };
                    let ty = self.parse_type_expr()?;
                    params.push(Param { cfgs: pcfgs, name: pname, is_mut, ty, span: pspan });
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
                self.expect(&TokenKind::RParen, "`)` after parameters")?;
                let ret = if self.eat(&TokenKind::Arrow) {
                    Some(self.parse_type_expr()?)
                } else {
                    None
                };
                let body = self.parse_block()?;
                ItemKind::Fn(FnDef { name, stage: stage_attr, custom: custom_attr, params, ret, body, span: nspan })
            }
            other => return Err(self.err(format!("unexpected token {other:?} at top level"))),
        };
        Ok(Item { cfgs, kind, span })
    }

    fn parse_fields(&mut self) -> Result<Vec<FieldDef>, ShaderError> {
        self.expect(&TokenKind::LBrace, "`{` to start struct fields")?;
        let mut fields = Vec::new();
        while !self.at(&TokenKind::RBrace) {
            let fattrs = self.parse_attrs()?;
            let (cfgs, rest) = Self::split_cfgs(fattrs);
            if !rest.is_empty() {
                return Err(self.err_at(rest[0].span.clone(), "only `#[cfg(...)]` is allowed on struct fields"));
            }
            let (name, span) = self.expect_ident("field name")?;
            self.expect(&TokenKind::Colon, "`:` after field name")?;
            let ty = self.parse_type_expr()?;
            fields.push(FieldDef { cfgs, name, ty, span });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RBrace, "`}` to close struct fields")?;
        Ok(fields)
    }

    pub(crate) fn parse_block(&mut self) -> Result<Block, ShaderError> {
        self.enter_depth()?;
        let res = (|| {
            let span = self.expect(&TokenKind::LBrace, "`{`")?;
            let mut stmts = Vec::new();
            let mut tail = None;
            while !self.at(&TokenKind::RBrace) && !matches!(self.cur().kind, TokenKind::Eof) {
                let attrs = self.parse_attrs()?;
                let (cfgs, rest) = Self::split_cfgs(attrs);
                let mut loop_ctrl = LoopControl::None;
                for a in &rest {
                    match a.kind {
                        AttrKind::Unroll => loop_ctrl = LoopControl::Unroll,
                        AttrKind::DontUnroll => loop_ctrl = LoopControl::DontUnroll,
                        _ => return Err(self.err_at(a.span.clone(), "unsupported attribute inside block")),
                    }
                }
                let sspan = self.cur().span.clone();
                if matches!(self.cur().kind, TokenKind::Let) {
                    let st = self.parse_let(cfgs, sspan)?;
                    stmts.push(st);
                } else if matches!(self.cur().kind, TokenKind::Const) {
                    let st = self.parse_local_const(cfgs, sspan)?;
                    stmts.push(st);
                } else if matches!(self.cur().kind, TokenKind::For) {
                    let st = self.parse_for(cfgs, loop_ctrl, sspan)?;
                    stmts.push(st);
                } else if matches!(self.cur().kind, TokenKind::While) {
                    let st = self.parse_while(cfgs, loop_ctrl, sspan)?;
                    stmts.push(st);
                } else if matches!(self.cur().kind, TokenKind::Loop) {
                    self.bump();
                    let body = self.parse_block()?;
                    stmts.push(Stmt { cfgs, kind: StmtKind::Loop { control: loop_ctrl, body }, span: sspan });
                } else if matches!(self.cur().kind, TokenKind::Break) {
                    self.bump();
                    self.expect(&TokenKind::Semi, "`;` after `break`")?;
                    stmts.push(Stmt { cfgs, kind: StmtKind::Break, span: sspan });
                } else if matches!(self.cur().kind, TokenKind::Continue) {
                    self.bump();
                    self.expect(&TokenKind::Semi, "`;` after `continue`")?;
                    stmts.push(Stmt { cfgs, kind: StmtKind::Continue, span: sspan });
                } else if matches!(self.cur().kind, TokenKind::Discard) {
                    self.bump();
                    self.expect(&TokenKind::Semi, "`;` after `discard`")?;
                    stmts.push(Stmt { cfgs, kind: StmtKind::Discard, span: sspan });
                } else if matches!(self.cur().kind, TokenKind::Return) {
                    self.bump();
                    let expr = if self.at(&TokenKind::Semi) { None } else { Some(self.parse_expr(0)?) };
                    self.expect(&TokenKind::Semi, "`;` after `return`")?;
                    stmts.push(Stmt { cfgs, kind: StmtKind::Return(expr), span: sspan });
                } else if matches!(self.cur().kind, TokenKind::LBrace) {
                    let b = self.parse_block()?;
                    stmts.push(Stmt { cfgs, kind: StmtKind::Block(b), span: sspan });
                } else if matches!(self.cur().kind, TokenKind::If) {
                    // Could be an `if` statement or a tail `if` expression before `}`.
                    let st = self.parse_if_stmt(cfgs, sspan)?;
                    if self.at(&TokenKind::RBrace) {
                        if let Some(expr) = Self::stmt_to_if_expr(&st) {
                            tail = Some(Box::new(expr));
                            break;
                        }
                    }
                    stmts.push(st);
                } else {
                    let expr = self.parse_expr(0)?;
                    if let Some(op) = self.eat_assign_op() {
                        let value = self.parse_expr(0)?;
                        self.expect(&TokenKind::Semi, "`;` after assignment")?;
                        stmts.push(Stmt { cfgs, kind: StmtKind::Assign { op, target: expr, value }, span: sspan });
                    } else if self.eat(&TokenKind::Semi) {
                        stmts.push(Stmt { cfgs, kind: StmtKind::Expr(expr), span: sspan });
                    } else if self.at(&TokenKind::RBrace) && cfgs.is_empty() {
                        tail = Some(Box::new(expr));
                        break;
                    } else {
                        return Err(self.err("expected `;` or assignment operator after expression"));
                    }
                }
            }
            self.expect(&TokenKind::RBrace, "`}` to close block")?;
            Ok(Block { stmts, tail, span })
        })();
        self.leave_depth();
        res
    }

    fn stmt_to_if_expr(st: &Stmt) -> Option<Expr> {
        if !st.cfgs.is_empty() {
            return None;
        }
        let StmtKind::If { cond, then_br, else_br: Some(eb) } = &st.kind else {
            return None;
        };
        then_br.tail.as_ref()?;
        let else_block = match eb {
            ElseBranch::Block(b) if b.tail.is_some() => b.clone(),
            ElseBranch::If(nested) => {
                let inner = Self::stmt_to_if_expr(nested)?;
                Block { stmts: Vec::new(), tail: Some(Box::new(inner)), span: nested.span.clone() }
            }
            _ => return None,
        };
        Some(Expr {
            kind: ExprKind::IfExpr { cond: Box::new(cond.clone()), then_br: then_br.clone(), else_br: else_block },
            span: st.span.clone(),
        })
    }

    fn parse_let(&mut self, cfgs: Vec<CfgExpr>, span: Span) -> Result<Stmt, ShaderError> {
        self.bump(); // `let`
        let is_mut = self.eat(&TokenKind::Mut);
        let (name, _) = self.expect_ident("variable name")?;
        let ty = if self.eat(&TokenKind::Colon) { Some(self.parse_type_expr()?) } else { None };
        let init = if self.eat(&TokenKind::Eq) { Some(self.parse_expr(0)?) } else { None };
        if ty.is_none() && init.is_none() {
            return Err(self.err_at(span, "`let` binding requires either a type annotation or an initializer"));
        }
        self.expect(&TokenKind::Semi, "`;` after `let` binding")?;
        Ok(Stmt { cfgs, kind: StmtKind::Let { name, is_mut, ty, init }, span })
    }

    fn parse_local_const(&mut self, cfgs: Vec<CfgExpr>, span: Span) -> Result<Stmt, ShaderError> {
        self.bump(); // `const`
        let (name, _) = self.expect_ident("constant name")?;
        self.expect(&TokenKind::Colon, "`:` after constant name")?;
        let ty = self.parse_type_expr()?;
        self.expect(&TokenKind::Eq, "`=` in constant declaration")?;
        let value = self.parse_expr(0)?;
        self.expect(&TokenKind::Semi, "`;` after constant declaration")?;
        Ok(Stmt { cfgs, kind: StmtKind::Const { name, ty, value }, span })
    }

    fn parse_if_stmt(&mut self, cfgs: Vec<CfgExpr>, span: Span) -> Result<Stmt, ShaderError> {
        self.enter_depth()?;
        let res = (|| {
            self.bump(); // `if`
            let cond = self.parse_expr_no_struct()?;
            let then_br = self.parse_block()?;
            let else_br = if self.eat(&TokenKind::Else) {
                if matches!(self.cur().kind, TokenKind::If) {
                    let nspan = self.cur().span.clone();
                    Some(ElseBranch::If(Box::new(self.parse_if_stmt(Vec::new(), nspan)?)))
                } else {
                    Some(ElseBranch::Block(self.parse_block()?))
                }
            } else {
                None
            };
            Ok(Stmt { cfgs, kind: StmtKind::If { cond, then_br, else_br }, span })
        })();
        self.leave_depth();
        res
    }

    fn parse_for(&mut self, cfgs: Vec<CfgExpr>, control: LoopControl, span: Span) -> Result<Stmt, ShaderError> {
        self.bump(); // `for`
        let (var, _) = self.expect_ident("loop variable name")?;
        self.expect(&TokenKind::In, "`in` after loop variable")?;
        let start = self.parse_expr_no_struct()?;
        let inclusive = if self.eat(&TokenKind::DotDotEq) {
            true
        } else {
            self.expect(&TokenKind::DotDot, "`..` or `..=` in `for` range")?;
            false
        };
        let end = self.parse_expr_no_struct()?;
        let body = self.parse_block()?;
        Ok(Stmt { cfgs, kind: StmtKind::For { var, start, end, inclusive, control, body }, span })
    }

    fn parse_while(&mut self, cfgs: Vec<CfgExpr>, control: LoopControl, span: Span) -> Result<Stmt, ShaderError> {
        self.bump(); // `while`
        let cond = self.parse_expr_no_struct()?;
        let body = self.parse_block()?;
        Ok(Stmt { cfgs, kind: StmtKind::While { cond, control, body }, span })
    }

    fn eat_assign_op(&mut self) -> Option<AssignOp> {
        let op = match self.cur().kind {
            TokenKind::Eq => AssignOp::Assign,
            TokenKind::PlusEq => AssignOp::Add,
            TokenKind::MinusEq => AssignOp::Sub,
            TokenKind::StarEq => AssignOp::Mul,
            TokenKind::SlashEq => AssignOp::Div,
            TokenKind::PercentEq => AssignOp::Rem,
            TokenKind::AmpEq => AssignOp::BitAnd,
            TokenKind::PipeEq => AssignOp::BitOr,
            TokenKind::CaretEq => AssignOp::BitXor,
            TokenKind::ShlEq => AssignOp::Shl,
            TokenKind::ShrEq => AssignOp::Shr,
            _ => return None,
        };
        self.bump();
        Some(op)
    }
}
