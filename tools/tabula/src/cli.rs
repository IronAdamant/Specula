//! A command's arguments: `--name value` and `--flag`, nothing else (the reader of
//! `tools/examen/src/cli.rs`, with what this tool reads).

/// The arguments still to be read.
pub struct Args(Vec<String>);

impl Args {
    pub fn new(args: Vec<String>) -> Args {
        Args(args)
    }

    /// Whether `--name` is among the arguments still to be read (nothing is taken out).
    pub fn has(&self, name: &str) -> bool {
        self.0.iter().any(|a| a == name)
    }

    /// Whether `--name` was given (it is taken out).
    pub fn flag(&mut self, name: &str) -> bool {
        match self.0.iter().position(|a| a == name) {
            Some(i) => {
                self.0.remove(i);
                true
            }
            None => false,
        }
    }

    /// The value after `--name`, if it was given (both are taken out).
    pub fn value(&mut self, name: &str) -> Result<Option<String>, String> {
        let Some(i) = self.0.iter().position(|a| a == name) else { return Ok(None) };
        if i + 1 >= self.0.len() {
            return Err(format!("{name} takes a value"));
        }
        self.0.remove(i);
        Ok(Some(self.0.remove(i)))
    }

    /// Every value given after `--name`, in order (all are taken out).
    pub fn values(&mut self, name: &str) -> Result<Vec<String>, String> {
        let mut out = Vec::new();
        while let Some(v) = self.value(name)? {
            out.push(v);
        }
        Ok(out)
    }

    /// `value`, as a whole number, or `default`.
    pub fn number(&mut self, name: &str, default: u64) -> Result<u64, String> {
        match self.value(name)? {
            Some(v) => v.parse().map_err(|_| format!("{name} takes a whole number, not {v:?}")),
            None => Ok(default),
        }
    }

    /// A comma-separated list after `--name` (empty when it was not given).
    pub fn list(&mut self, name: &str) -> Result<Vec<String>, String> {
        Ok(self.value(name)?.map(|v| v.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect()).unwrap_or_default())
    }

    /// Fails when something was given that no one read.
    pub fn done(self) -> Result<(), String> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(format!("unknown argument(s): {}", self.0.join(" ")))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Args {
        Args::new(list.iter().map(|s| (*s).to_owned()).collect())
    }

    #[test]
    fn values_lists_and_what_nobody_read() {
        let mut a = args(&["--subdiv", "1", "--mesh", "Body, #2,", "--extra"]);
        assert_eq!(a.number("--subdiv", 0), Ok(1));
        assert_eq!(a.number("--pct", 50), Ok(50));
        assert_eq!(a.list("--mesh").unwrap(), ["Body", "#2"]);
        assert!(!a.flag("--accept-lean"));
        assert_eq!(a.done(), Err("unknown argument(s): --extra".to_owned()));
        assert!(args(&["--out"]).value("--out").is_err());
        assert!(args(&["--subdiv", "many"]).number("--subdiv", 0).is_err());
        assert!(args(&[]).done().is_ok());
        let mut r = args(&["--ref", "a", "--out", "o", "--ref", "b"]);
        assert_eq!(r.values("--ref").unwrap(), ["a", "b"]);
        assert_eq!(r.values("--ref").unwrap(), Vec::<String>::new());
        assert_eq!(r.value("--out"), Ok(Some("o".to_owned())));
        assert!(args(&["--ref", "a", "--ref"]).values("--ref").is_err());
    }
}
