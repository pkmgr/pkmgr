use std::path::Path;

use anyhow::Result;

struct Migration {
    spec_version: &'static str,
    apply: fn(&Path) -> Result<()>,
}

const MIGRATIONS: &[Migration] = &[];

pub fn run(data_dir: &Path, recorded_version: Option<&str>) -> Result<()> {
    run_steps(data_dir, recorded_version, MIGRATIONS)
}

fn run_steps(
    data_dir: &Path,
    recorded_version: Option<&str>,
    migrations: &[Migration],
) -> Result<()> {
    for migration in migrations {
        if recorded_version.is_none_or(|version| version < migration.spec_version) {
            (migration.apply)(data_dir)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Migration, run, run_steps};
    use anyhow::Result;
    use std::fs;
    use std::path::Path;
    use tempfile::tempdir;

    fn apply_fixture_step(data_dir: &Path) -> Result<()> {
        fs::write(data_dir.join("fixture-step.txt"), "fixture step ran\n")?;
        Ok(())
    }

    #[test]
    fn runner_applies_a_supplied_fixture_step() {
        let temp = tempdir().expect("temporary fixture directory");
        let fixture_step = [Migration {
            spec_version: "202612311450",
            apply: apply_fixture_step,
        }];

        run_steps(temp.path(), None, &fixture_step).expect("run fixture migration");

        assert_eq!(
            fs::read_to_string(temp.path().join("fixture-step.txt"))
                .expect("read fixture step output"),
            "fixture step ran\n"
        );
    }

    #[test]
    fn empty_migration_list_does_not_change_fixture_data() {
        let temp = tempdir().expect("temporary fixture directory");
        let fixture = temp.path().join("existing-data.txt");
        fs::write(&fixture, "user data\n").expect("write fixture data");

        run(temp.path(), None).expect("run empty migrations");

        assert_eq!(
            fs::read_to_string(fixture).expect("read fixture data"),
            "user data\n"
        );
        assert_eq!(
            fs::read_dir(temp.path())
                .expect("list fixture directory")
                .count(),
            1
        );
    }
}
