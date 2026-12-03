use crate::menu::{is_dns_name, MAX_HOSTS_NAMES, MAX_PROGRAM_PATH};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const FILE: &str = "approved.json";
pub const MAX_PROGRAMS: usize = 16;
pub const NAME_FLAG: &str = "--approve-name";
pub const PROGRAM_FLAG: &str = "--approve-program";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Approvals {
    #[serde(default)]
    pub names: Vec<String>,
    #[serde(default)]
    pub programs: Vec<String>,
}

pub fn is_absolute_program(program: &str) -> bool {
    let bytes = program.as_bytes();
    let windows =
        bytes.len() > 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\';
    (program.starts_with('/') || windows)
        && program.len() <= MAX_PROGRAM_PATH
        && !program.chars().any(|c| c.is_control() || c == '"')
}

impl Approvals {
    pub fn parse(args: &[&str]) -> Result<Self, String> {
        let mut approvals = Self::default();
        let mut rest = args.iter();
        while let Some(flag) = rest.next() {
            let value = rest
                .next()
                .ok_or_else(|| format!("{flag} needs a value"))?
                .to_string();
            match *flag {
                NAME_FLAG => {
                    if !is_dns_name(&value) {
                        return Err(format!("\"{value}\" is not a lowercase DNS name"));
                    }
                    if !approvals.names.contains(&value) {
                        approvals.names.push(value);
                    }
                }
                PROGRAM_FLAG => {
                    if !is_absolute_program(&value) {
                        return Err(format!("\"{value}\" is not an absolute program path"));
                    }
                    if !approvals.programs.contains(&value) {
                        approvals.programs.push(value);
                    }
                }
                other => return Err(format!("\"{other}\" is not an install option")),
            }
        }
        if approvals.names.len() > MAX_HOSTS_NAMES {
            return Err(format!("at most {MAX_HOSTS_NAMES} names can be approved"));
        }
        if approvals.programs.len() > MAX_PROGRAMS {
            return Err(format!("at most {MAX_PROGRAMS} programs can be approved"));
        }
        Ok(approvals)
    }

    pub fn args(&self) -> Vec<String> {
        let names = self.names.iter().map(|name| (NAME_FLAG, name));
        let programs = self.programs.iter().map(|program| (PROGRAM_FLAG, program));
        names
            .chain(programs)
            .flat_map(|(flag, value)| [flag.to_string(), value.clone()])
            .collect()
    }

    pub fn load(state_dir: &Path) -> Self {
        let path = state_dir.join(FILE);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Self::default(),
            Err(err) => {
                log::warn!("cannot read {}: {err}; nothing is approved", path.display());
                return Self::default();
            }
        };
        let parsed = serde_json::from_str::<Self>(&text).map_err(|err| err.to_string());
        let checked = parsed.and_then(|approvals| {
            Self::parse(
                &approvals
                    .args()
                    .iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>(),
            )
        });
        checked.unwrap_or_else(|err| {
            log::warn!(
                "{} is not valid ({err}); nothing is approved",
                path.display()
            );
            Self::default()
        })
    }

    pub fn encode(&self) -> String {
        serde_json::to_string_pretty(self).expect("approvals serialize")
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty() && self.programs.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_names_and_programs_and_round_trips_through_args() {
        let approvals = Approvals::parse(&[
            NAME_FLAG,
            "api.example-game.net",
            PROGRAM_FLAG,
            "/games/example/game.exe",
            NAME_FLAG,
            "api.example-game.net",
        ])
        .unwrap();
        assert_eq!(approvals.names, ["api.example-game.net"]);
        assert_eq!(approvals.programs, ["/games/example/game.exe"]);
        let args = approvals.args();
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        assert_eq!(Approvals::parse(&args).unwrap(), approvals);
    }

    #[test]
    fn refuses_bad_values() {
        for args in [
            &[NAME_FLAG][..],
            &[NAME_FLAG, "Not A Name"],
            &[NAME_FLAG, "localhost"],
            &[PROGRAM_FLAG, "relative/game.exe"],
            &[PROGRAM_FLAG, "/games/\"quoted\".exe"],
            &["--approve-everything", "yes"],
        ] {
            assert!(Approvals::parse(args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn a_missing_or_broken_file_approves_nothing() {
        let dir = std::env::temp_dir().join(format!("approvals-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(Approvals::load(&dir).is_empty());
        std::fs::write(dir.join(FILE), "{\"names\": [\"Bad Name\"]}").unwrap();
        assert!(Approvals::load(&dir).is_empty());
        let good = Approvals {
            names: vec!["api.example-game.net".to_string()],
            programs: Vec::new(),
        };
        std::fs::write(dir.join(FILE), good.encode()).unwrap();
        assert_eq!(Approvals::load(&dir), good);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
