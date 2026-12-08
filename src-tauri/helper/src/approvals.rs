use crate::menu::{allowed, is_dns_name, is_owner, MAX_HOSTS_NAMES, MAX_PROGRAM_PATH};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const FILE: &str = "approved.json";
pub const MAX_PROGRAMS: usize = 16;
pub const MAX_OWNERS: usize = 32;
pub const OWNER_FLAG: &str = "--approve-for";
pub const NAME_FLAG: &str = "--approve-name";
pub const PROGRAM_FLAG: &str = "--approve-program";

/// What an administrator approved, per cartridge (`publisher/id`): a name or program approved for
/// one cartridge is refused to every other.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Approvals {
    #[serde(default)]
    pub owners: Vec<Owned>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Owned {
    pub owner: String,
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
    /// `--approve-for <publisher/id>` starts a cartridge's approvals; the `--approve-name` and
    /// `--approve-program` flags after it belong to that cartridge.
    pub fn parse(args: &[&str]) -> Result<Self, String> {
        let mut approvals = Self::default();
        let mut rest = args.iter();
        while let Some(flag) = rest.next() {
            let value = rest
                .next()
                .ok_or_else(|| format!("{flag} needs a value"))?
                .to_string();
            if *flag == OWNER_FLAG {
                if !is_owner(&value) {
                    return Err(format!("\"{value}\" is not a publisher/id pair"));
                }
                approvals.owned(&value);
                continue;
            }
            let owned = approvals
                .owners
                .last_mut()
                .ok_or_else(|| format!("{flag} must follow {OWNER_FLAG} <publisher/id>"))?;
            match *flag {
                NAME_FLAG => {
                    if !is_dns_name(&value) {
                        return Err(format!("\"{value}\" is not a lowercase DNS name"));
                    }
                    if !owned.names.contains(&value) {
                        owned.names.push(value);
                    }
                }
                PROGRAM_FLAG => {
                    if !is_absolute_program(&value) {
                        return Err(format!("\"{value}\" is not an absolute program path"));
                    }
                    if !owned.programs.contains(&value) {
                        owned.programs.push(value);
                    }
                }
                other => return Err(format!("\"{other}\" is not an install option")),
            }
        }
        if approvals.owners.len() > MAX_OWNERS {
            return Err(format!("at most {MAX_OWNERS} cartridges can be approved"));
        }
        for owned in &approvals.owners {
            if owned.names.len() > MAX_HOSTS_NAMES {
                return Err(format!(
                    "at most {MAX_HOSTS_NAMES} names can be approved for {}",
                    owned.owner
                ));
            }
            if owned.programs.len() > MAX_PROGRAMS {
                return Err(format!(
                    "at most {MAX_PROGRAMS} programs can be approved for {}",
                    owned.owner
                ));
            }
        }
        approvals.owners.retain(|owned| !owned.is_empty());
        Ok(approvals)
    }

    /// Moves `owner` to the end (creating it if new), so the flags that follow add to it.
    fn owned(&mut self, owner: &str) -> &mut Owned {
        let owned = match self.owners.iter().position(|owned| owned.owner == owner) {
            Some(index) => self.owners.remove(index),
            None => Owned {
                owner: owner.to_string(),
                ..Owned::default()
            },
        };
        self.owners.push(owned);
        self.owners.last_mut().expect("just pushed")
    }

    pub fn approve_name(&mut self, owner: &str, name: &str) {
        let owned = self.owned(owner);
        if !owned.names.iter().any(|held| held == name) {
            owned.names.push(name.to_string());
        }
    }

    pub fn approve_program(&mut self, owner: &str, program: &str) {
        let owned = self.owned(owner);
        if !owned.programs.iter().any(|held| held == program) {
            owned.programs.push(program.to_string());
        }
    }

    pub fn names(&self, owner: &str) -> &[String] {
        self.get(owner).map_or(&[], |owned| &owned.names)
    }

    pub fn programs(&self, owner: &str) -> &[String] {
        self.get(owner).map_or(&[], |owned| &owned.programs)
    }

    /// What these approvals ask for that `approved` does not hold, per cartridge; the helper
    /// would refuse each of them.
    pub fn missing(&self, approved: &Approvals) -> Vec<Owned> {
        let canonical = |path: &str| Path::new(path).canonicalize().ok();
        self.owners
            .iter()
            .map(|owned| {
                let held = approved.programs(&owned.owner);
                Owned {
                    owner: owned.owner.clone(),
                    names: owned
                        .names
                        .iter()
                        .filter(|name| !allowed(name, approved.names(&owned.owner)))
                        .cloned()
                        .collect(),
                    programs: owned
                        .programs
                        .iter()
                        .filter(|program| {
                            !held.iter().any(|held| {
                                held == *program
                                    || canonical(held).is_some_and(|held| {
                                        canonical(program).as_ref() == Some(&held)
                                    })
                            })
                        })
                        .cloned()
                        .collect(),
                }
            })
            .filter(|owned| !owned.is_empty())
            .collect()
    }

    fn get(&self, owner: &str) -> Option<&Owned> {
        self.owners.iter().find(|owned| owned.owner == owner)
    }

    pub fn args(&self) -> Vec<String> {
        let mut args = Vec::new();
        for owned in self.owners.iter().filter(|owned| !owned.is_empty()) {
            args.extend([OWNER_FLAG.to_string(), owned.owner.clone()]);
            for name in &owned.names {
                args.extend([NAME_FLAG.to_string(), name.clone()]);
            }
            for program in &owned.programs {
                args.extend([PROGRAM_FLAG.to_string(), program.clone()]);
            }
        }
        args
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
        self.owners.iter().all(Owned::is_empty)
    }
}

impl Owned {
    pub fn is_empty(&self) -> bool {
        self.names.is_empty() && self.programs.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SFV: &str = "0123456789abcdef/sfv";
    const OTHER: &str = "fedcba9876543210/other";

    #[test]
    fn parses_names_and_programs_per_cartridge_and_round_trips_through_args() {
        let approvals = Approvals::parse(&[
            OWNER_FLAG,
            SFV,
            NAME_FLAG,
            "api.example-game.net",
            PROGRAM_FLAG,
            "/games/example/game.exe",
            OWNER_FLAG,
            OTHER,
            NAME_FLAG,
            "other.example.net",
            OWNER_FLAG,
            SFV,
            NAME_FLAG,
            "api.example-game.net",
        ])
        .unwrap();
        assert_eq!(approvals.names(SFV), ["api.example-game.net"]);
        assert_eq!(approvals.programs(SFV), ["/games/example/game.exe"]);
        assert_eq!(approvals.names(OTHER), ["other.example.net"]);
        assert!(approvals.programs(OTHER).is_empty());
        assert!(approvals.names("0123456789abcdef/else").is_empty());
        let args = approvals.args();
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        assert_eq!(Approvals::parse(&args).unwrap(), approvals);
    }

    #[test]
    fn refuses_bad_values() {
        for args in [
            &[NAME_FLAG, "api.example-game.net"][..],
            &[OWNER_FLAG][..],
            &[OWNER_FLAG, "no-slash"],
            &[OWNER_FLAG, "Upper/case"],
            &[OWNER_FLAG, SFV, NAME_FLAG],
            &[OWNER_FLAG, SFV, NAME_FLAG, "Not A Name"],
            &[OWNER_FLAG, SFV, NAME_FLAG, "localhost"],
            &[OWNER_FLAG, SFV, PROGRAM_FLAG, "relative/game.exe"],
            &[OWNER_FLAG, SFV, PROGRAM_FLAG, "/games/\"quoted\".exe"],
            &[OWNER_FLAG, SFV, "--approve-everything", "yes"],
        ] {
            assert!(Approvals::parse(args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn missing_lists_what_the_helper_would_refuse_per_cartridge() {
        let mut needed = Approvals::default();
        needed.approve_name(SFV, "api.example-game.net");
        needed.approve_name(SFV, "cabinet-test.invalid");
        needed.approve_program(SFV, "/games/example/game.exe");
        needed.approve_name(OTHER, "other.example.net");
        let mut approved = Approvals::default();
        approved.approve_name(OTHER, "other.example.net");
        approved.approve_name(OTHER, "api.example-game.net");
        assert_eq!(
            needed.missing(&approved),
            [Owned {
                owner: SFV.to_string(),
                names: vec!["api.example-game.net".to_string()],
                programs: vec!["/games/example/game.exe".to_string()],
            }]
        );
        approved.approve_name(SFV, "api.example-game.net");
        approved.approve_program(SFV, "/games/example/game.exe");
        assert!(needed.missing(&approved).is_empty());
    }

    #[test]
    fn a_cartridge_with_nothing_approved_is_dropped() {
        let approvals = Approvals::parse(&[OWNER_FLAG, SFV]).unwrap();
        assert!(approvals.is_empty());
        assert!(approvals.args().is_empty());
    }

    #[test]
    fn a_missing_broken_or_flat_file_approves_nothing() {
        let dir = std::env::temp_dir().join(format!("approvals-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(Approvals::load(&dir).is_empty());
        std::fs::write(
            dir.join(FILE),
            "{\"owners\": [{\"owner\": \"0123456789abcdef/sfv\", \"names\": [\"Bad Name\"]}]}",
        )
        .unwrap();
        assert!(Approvals::load(&dir).is_empty());
        std::fs::write(dir.join(FILE), "{\"names\": [\"api.example-game.net\"]}").unwrap();
        assert!(Approvals::load(&dir).is_empty());
        let mut good = Approvals::default();
        good.approve_name(SFV, "api.example-game.net");
        good.approve_program(SFV, "/games/example/game.exe");
        std::fs::write(dir.join(FILE), good.encode()).unwrap();
        assert_eq!(Approvals::load(&dir), good);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
