//! A release has two ways to its macOS archives: `release.yml` on GitHub, and
//! `packaging/macos/release.sh` on a Mac when GitHub has no macOS machine. They must give
//! the same files, and the usual way must keep building everything by itself.

use serde_yaml_ng::Value;
use std::collections::BTreeSet;

fn read(path: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap()
}

fn workflow() -> Value {
    serde_yaml_ng::from_str(&read(".github/workflows/release.yml")).unwrap()
}

/// `${{ github.event_name == 'E' && 'V' || '' }}` for `event`; a plain string as it is.
fn evaluate(value: &str, event: &str) -> String {
    let Some(expression) = value.strip_prefix("${{") else {
        return value.to_string();
    };
    let parts: Vec<&str> = expression.split('\'').collect();
    assert_eq!(parts.len(), 7, "{value}");
    assert_eq!(
        [parts[0], parts[2], parts[4], parts[5], parts[6]],
        [" github.event_name == ", " && ", " || ", "", " }}"],
        "{value}"
    );
    if parts[1] == event { parts[3] } else { "" }.to_string()
}

/// (target, machine) of every build job, put together in GitHub's order: `exclude` first,
/// then `include`, where an entry that matches no combination becomes one of its own.
fn builds(event: &str) -> BTreeSet<(String, String)> {
    let job = &workflow()["jobs"]["build"];
    let matrix = &job["strategy"]["matrix"];
    let list = |key: &str| matrix[key].as_sequence().unwrap().clone();
    let text = |v: &Value| v.as_str().unwrap().to_string();

    let excluded: Vec<String> = list("exclude")
        .iter()
        .map(|e| evaluate(e["target"].as_str().unwrap(), event))
        .collect();
    let mut targets: BTreeSet<String> = list("target").iter().map(text).collect();
    targets.retain(|t| !excluded.contains(t));
    let include = list("include");
    targets.extend(include.iter().map(|e| text(&e["target"])));

    assert_eq!(
        job["runs-on"].as_str(),
        Some("${{ matrix.os || 'macos-latest' }}")
    );
    targets
        .into_iter()
        .map(|target| {
            let os = include
                .iter()
                .find(|e| e["target"].as_str() == Some(&target))
                .map_or("macos-latest".to_string(), |e| text(&e["os"]));
            (target, os)
        })
        .collect()
}

fn set(pairs: &[(&str, &str)]) -> BTreeSet<(String, String)> {
    pairs
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect()
}

const LINUX: [(&str, &str); 2] = [
    ("aarch64-unknown-linux-gnu", "ubuntu-22.04-arm"),
    ("x86_64-unknown-linux-gnu", "ubuntu-22.04"),
];

#[test]
fn a_tag_builds_all_four_targets_and_publishes_them() {
    let mut all = LINUX.to_vec();
    all.push(("aarch64-apple-darwin", "macos-latest"));
    all.push(("x86_64-apple-darwin", "macos-latest"));
    assert_eq!(builds("push"), set(&all));

    let workflow = workflow();
    assert_eq!(workflow["on"]["push"]["tags"][0].as_str(), Some("v[0-9]*"));
    assert_eq!(
        workflow["jobs"]["apt"]["if"].as_str(),
        Some("github.event_name == 'push'")
    );
}

#[test]
fn a_run_by_hand_builds_linux_alone_into_a_draft() {
    assert_eq!(builds("workflow_dispatch"), set(&LINUX));

    let workflow = workflow();
    let steps = workflow["jobs"]["release"]["steps"].as_sequence().unwrap();
    let create = steps
        .iter()
        .find(|s| s["name"].as_str() == Some("Create release"))
        .unwrap();
    assert_eq!(
        create["with"]["draft"].as_str(),
        Some("${{ github.event_name == 'workflow_dispatch' }}")
    );
}

/// By hand the run starts from master, for a tag that may be older than the workflow: every
/// step must take the tag from the input, and the sources from the tag.
#[test]
fn a_run_by_hand_builds_the_tag_it_is_given() {
    let workflow = workflow();
    let input = &workflow["on"]["workflow_dispatch"]["inputs"]["tag"];
    assert_eq!(input["required"].as_bool(), Some(true));
    assert_eq!(
        workflow["env"]["TAG"].as_str(),
        Some("${{ inputs.tag || github.ref_name }}")
    );
    for job in ["build", "release"] {
        let steps = workflow["jobs"][job]["steps"].as_sequence().unwrap();
        let checkout = steps
            .iter()
            .find(|s| {
                s["uses"]
                    .as_str()
                    .is_some_and(|u| u.starts_with("actions/checkout@"))
            })
            .unwrap();
        assert_eq!(
            checkout["with"]["ref"].as_str(),
            Some("${{ inputs.tag && format('refs/tags/{0}', inputs.tag) || '' }}"),
            "{job}"
        );
        // The name of the ref is master there.
        let text = serde_yaml_ng::to_string(&workflow["jobs"][job]).unwrap();
        assert!(!text.contains("ref_name"), "{text}");
        assert!(!text.contains("REF_NAME"), "{text}");
    }
}

/// The value of `NAME="…"` in the script.
fn script_value(name: &str) -> String {
    let script = read("packaging/macos/release.sh");
    let start = format!("{name}=\"");
    let line = script
        .lines()
        .find_map(|l| l.trim_start_matches("export ").strip_prefix(&start))
        .unwrap();
    line.trim_end_matches('"').to_string()
}

#[test]
fn the_script_builds_what_a_run_by_hand_leaves_out() {
    let names = |pairs: BTreeSet<(String, String)>| -> BTreeSet<String> {
        pairs.into_iter().map(|(target, _)| target).collect()
    };
    let ours: BTreeSet<String> = script_value("TARGETS")
        .split(' ')
        .map(str::to_string)
        .collect();
    let theirs = names(builds("workflow_dispatch"));
    let linux: BTreeSet<String> = script_value("LINUX_TARGETS")
        .split(' ')
        .map(str::to_string)
        .collect();
    assert_eq!(linux, theirs);
    assert!(ours.is_disjoint(&theirs));
    assert_eq!(&ours | &theirs, names(builds("push")));
}

/// Both ways to a macOS binary build it for the same macOS, the one the README names, and
/// check it with the same script.
#[test]
fn both_ways_build_for_the_same_macos() {
    let workflow = workflow();
    for name in ["MACOSX_DEPLOYMENT_TARGET", "RUSTFLAGS"] {
        assert_eq!(
            Some(script_value(name).as_str()),
            workflow["env"][name].as_str(),
            "{name}"
        );
    }
    let macos = script_value("MACOSX_DEPLOYMENT_TARGET");
    let major = macos.strip_suffix(".0").unwrap();
    assert!(read("README.md").contains(&format!("macOS {major} or newer")));

    let steps = workflow["jobs"]["build"]["steps"].as_sequence().unwrap();
    let position = |name: &str| {
        steps
            .iter()
            .position(|s| s["name"].as_str() == Some(name))
            .unwrap()
    };
    let check = &steps[position("Check the macOS binary")];
    assert_eq!(
        check["if"].as_str(),
        Some("endsWith(matrix.target, 'apple-darwin')")
    );
    assert!(check["run"]
        .as_str()
        .unwrap()
        .starts_with("packaging/macos/check.sh ${{ matrix.target }} "));
    assert!(position("Build") < position("Check the macOS binary"));
    assert!(position("Check the macOS binary") < position("Package"));
}

/// The script and the workflow's own steps, run against stand-ins for cargo, gh and
/// Apple's tools. The script needs a Mac.
#[cfg(target_os = "macos")]
mod on_a_mac {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use std::process::{Command, Output};

    const TAG: &str = "v1.2.3";

    struct Project {
        dir: tempfile::TempDir,
    }

    impl Project {
        /// A repository at the tag, and a draft with the files a run by hand leaves.
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let project = Project { dir };
            let root = project.root();
            for d in ["packaging/macos", "bin", "draft"] {
                std::fs::create_dir_all(root.join(d)).unwrap();
            }
            for script in ["packaging/macos/release.sh", "packaging/macos/check.sh"] {
                let from = Path::new(env!("CARGO_MANIFEST_DIR")).join(script);
                std::fs::copy(from, root.join(script)).unwrap();
            }
            for (name, text) in [
                ("Cargo.toml", "[package]\nversion = \"1.2.3\"\n"),
                ("README.md", "readme\n"),
                ("LICENSE", "license\n"),
                ("gh.log", ""),
                ("is_draft", "true\n"),
                ("runs", ""),
                ("pushed", "v1.2.3\n"),
            ] {
                std::fs::write(root.join(name), text).unwrap();
            }
            // The program it "builds" remembers the macOS version it was built for.
            project.tool(
                "cargo",
                "json=; for a; do case $a in --target-dir) dir=$2;; --target) target=$2;;\n\
                   --message-format=*) json=1;; esac; shift; done\n\
                 d=$dir/$target/release; out=$d/build/duckdb/out\n\
                 if [ $json ]; then echo '{\"reason\":\"compiler-artifact\"}'\n\
                   echo \"{\\\"reason\\\":\\\"build-script-executed\\\",\\\"out_dir\\\":\\\"$out\\\"}\"; exit; fi\n\
                 mkdir -p $out; echo \"# ${CPP_MACOS:-$MACOSX_DEPLOYMENT_TARGET}\" > $out/libduckdb.a\n\
                 printf '#!/bin/sh\\necho rowq 1.2.3\\n# %s\\n' $MACOSX_DEPLOYMENT_TARGET > $d/rowq\n\
                 chmod 700 $d/rowq",
            );
            project.tool("rustup", ":");
            project.tool(
                "lipo",
                "case $2 in *aarch64*) echo arm64;; *) echo x86_64;; esac",
            );
            project.tool(
                "otool",
                "case $1 in\n\
                 -l) echo ' cmd LC_BUILD_VERSION'; echo \" minos $(tail -n 1 $2 | cut -c 3-)\"; echo ' version 9';;\n\
                 -L) echo \"$2:\"; printf '\\t%s (x)\\n' ${LIBRARY:-/usr/lib/libSystem.B.dylib};;\n\
                 esac",
            );
            project.tool(
                "gh",
                "root=$(cd \"$(dirname \"$0\")/..\" && pwd)\n\
                 echo \"$*\" >> \"$root/gh.log\"\n\
                 case \"$*\" in\n\
                 'api '*) git -C \"$root\" rev-parse \"$(cat \"$root/pushed\")\";;\n\
                 *'--json isDraft'*) cat \"$root/is_draft\";;\n\
                 'run list'*) cat \"$root/runs\";;\n\
                 'release download'*) while [ \"$1\" != --dir ]; do shift; done\n\
                   for f in \"$root\"/draft/*; do case $f in *apple*) ;; *) cp \"$f\" \"$2\";; esac; done;;\n\
                 'release upload'*) if [ -e \"$root/cut\" ]; then rm \"$root/draft/SHA256SUMS\"; exit 1; fi\n\
                   for f; do case $f in *.gz|SHA256SUMS) cp \"$f\" \"$root/draft\";; esac; done;;\n\
                 *'--json assets'*) cd \"$root/draft\" && shasum -a 256 -- *;;\n\
                 esac",
            );
            project.sh(
                "git init -q && git add Cargo.toml README.md LICENSE packaging && \
                 git -c user.name=t -c user.email=t@t -c commit.gpgsign=false commit -qm t && git tag v1.2.3 && \
                 cd draft && for f in rowq-v1.2.3-x86_64-unknown-linux-gnu.tar.gz \
                 rowq-v1.2.3-aarch64-unknown-linux-gnu.tar.gz rowq_1.2.3-1_amd64.deb \
                 rowq_1.2.3-1_arm64.deb; do echo $f > $f; done && \
                 shasum -a 256 -- * > ../sums && mv ../sums SHA256SUMS",
            );
            project
        }

        fn root(&self) -> &Path {
            self.dir.path()
        }

        fn tool(&self, name: &str, body: &str) {
            let path = self.root().join("bin").join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }

        fn command(&self, program: &str) -> Command {
            let mut command = Command::new(program);
            let path = std::env::var("PATH").unwrap();
            command
                .current_dir(self.root())
                .env("PATH", format!("{}/bin:{path}", self.root().display()));
            command
        }

        fn sh(&self, script: &str) -> String {
            let out = self
                .command("bash")
                .args(["-e", "-c", script])
                .output()
                .unwrap();
            assert!(out.status.success(), "{out:?}");
            String::from_utf8(out.stdout).unwrap()
        }

        fn release(&self, flags: &[&str]) -> Output {
            self.release_with(flags, &[])
        }

        fn release_with(&self, flags: &[&str], env: &[(&str, &str)]) -> Output {
            self.command("bash")
                .envs(env.iter().copied())
                .args([
                    "-c",
                    "umask 077; exec packaging/macos/release.sh \"$@\"",
                    "-",
                ])
                .arg(TAG)
                .args(flags)
                .output()
                .unwrap()
        }

        fn gh_calls(&self) -> String {
            std::fs::read_to_string(self.root().join("gh.log")).unwrap()
        }

        fn refuses(&self, reason: &str) {
            self.refuses_with(&[], reason);
        }

        fn refuses_with(&self, env: &[(&str, &str)], reason: &str) {
            let out = self.release_with(&["--publish"], env);
            assert!(!out.status.success());
            let err = String::from_utf8_lossy(&out.stderr).into_owned();
            assert!(err.contains(reason), "{err}");
            let calls = self.gh_calls();
            for write in ["upload", "edit", "workflow"] {
                assert!(!calls.contains(write), "{calls}");
            }
        }
    }

    /// Mode and name of each entry.
    fn listing(project: &Project, archive: &str) -> BTreeSet<String> {
        project
            .sh(&format!("tar -tvzf {archive}"))
            .lines()
            .map(|l| {
                let f: Vec<&str> = l.split_whitespace().collect();
                format!("{} {}", f[0], f[8])
            })
            .collect()
    }

    #[test]
    fn an_archive_of_the_script_is_like_one_of_the_workflow() {
        let project = Project::new();
        let out = project.release(&[]);
        assert!(out.status.success(), "{out:?}");

        let workflow = workflow();
        let steps = workflow["jobs"]["build"]["steps"].as_sequence().unwrap();
        let package = steps
            .iter()
            .find(|s| s["name"].as_str() == Some("Package"))
            .unwrap()["run"]
            .as_str()
            .unwrap();
        for target in ["aarch64-apple-darwin", "x86_64-apple-darwin"] {
            // GitHub's machines have the usual umask, and git gives files the usual modes.
            project.sh(&format!(
                "umask 022; chmod 755 target/{target}/release/rowq; chmod 644 README.md LICENSE\n\
                 export TAG={TAG} GITHUB_ENV=env BIN_NAME=rowq\n{}",
                package.replace("${{ matrix.target }}", target)
            ));
            let name = format!("rowq-{TAG}-{target}.tar.gz");
            let theirs = listing(&project, &name);
            assert_eq!(theirs.len(), 4, "{theirs:?}");
            let ours = listing(
                &project,
                &format!("target/macos-release/{TAG}/files/{name}"),
            );
            assert_eq!(ours, theirs);
        }
    }

    #[test]
    fn without_the_flag_nothing_is_asked_of_github() {
        let project = Project::new();
        let out = project.release(&[]);
        assert!(out.status.success(), "{out:?}");
        assert_eq!(project.gh_calls(), "");
    }

    #[test]
    fn with_the_flag_the_draft_is_completed_and_then_published() {
        let project = Project::new();
        // The second time over the files of the first, as after a failure half-way.
        for _ in 0..2 {
            std::fs::write(project.root().join("gh.log"), "").unwrap();
            let out = project.release(&["--publish"]);
            assert!(out.status.success(), "{out:?}");
            let calls = project.gh_calls();
            let writes: Vec<&str> = calls
                .lines()
                .filter(|l| {
                    ["release upload", "release edit", "workflow run"]
                        .iter()
                        .any(|w| l.starts_with(w))
                })
                .collect();
            assert_eq!(writes.len(), 3, "{calls}");
            assert!(writes[0].starts_with("release upload v1.2.3"));
            assert!(writes[1].starts_with("release edit v1.2.3"));
            assert!(writes[1].ends_with("--draft=false"));
            assert!(writes[2].starts_with("workflow run apt.yml"));
            let sums = project.sh("cd draft && shasum -a 256 -c SHA256SUMS && ls");
            assert_eq!(sums.matches(": OK").count(), 6, "{sums}");
        }
    }

    #[test]
    fn a_damaged_linux_file_stops_it() {
        let project = Project::new();
        project.sh("echo other > draft/rowq_1.2.3-1_amd64.deb");
        project.refuses("rowq_1.2.3-1_amd64.deb is damaged");
    }

    #[test]
    fn a_missing_linux_file_stops_it() {
        let project = Project::new();
        project.sh("rm draft/rowq_1.2.3-1_arm64.deb");
        project.refuses("no .deb for arm64");
    }

    #[test]
    fn a_published_release_is_left_alone() {
        let project = Project::new();
        std::fs::write(project.root().join("is_draft"), "false\n").unwrap();
        project.refuses("already published");
    }

    #[test]
    fn a_run_still_going_stops_it() {
        let project = Project::new();
        std::fs::write(project.root().join("runs"), "42\n").unwrap();
        project.refuses("still running: 42");
    }

    /// `gh release upload --clobber` deletes the old file before it sends the new one.
    #[test]
    fn an_upload_cut_short_can_be_repeated() {
        let project = Project::new();
        std::fs::write(project.root().join("cut"), "").unwrap();
        let out = project.release(&["--publish"]);
        assert!(!out.status.success());
        assert!(!project.gh_calls().contains("release edit"));
        assert!(!project.root().join("draft/SHA256SUMS").exists());

        std::fs::remove_file(project.root().join("cut")).unwrap();
        let out = project.release(&["--publish"]);
        assert!(out.status.success(), "{out:?}");
        assert!(project.gh_calls().contains("release edit"));
        let sums = project.sh("cd draft && shasum -a 256 -c SHA256SUMS");
        assert_eq!(sums.matches(": OK").count(), 6, "{sums}");
    }

    #[test]
    fn the_sources_are_those_of_the_tag() {
        let project = Project::new();
        project.sh(
            "echo later > README.md && sed -i '' s/1.2.3/1.3.0/ Cargo.toml && \
             git -c user.name=t -c user.email=t@t -c commit.gpgsign=false commit -qam later",
        );
        let out = project.release(&[]);
        assert!(out.status.success(), "{out:?}");
        let name = format!("rowq-{TAG}-aarch64-apple-darwin");
        let readme = project.sh(&format!(
            "tar -xOzf target/macos-release/{TAG}/files/{name}.tar.gz {name}/README.md"
        ));
        assert_eq!(readme, "readme\n");
    }

    #[test]
    fn a_tag_that_is_elsewhere_on_github_stops_it() {
        let project = Project::new();
        project.sh(
            "git -c user.name=t -c user.email=t@t -c commit.gpgsign=false \
             commit -q --allow-empty -m later && git rev-parse HEAD > pushed",
        );
        project.refuses("on GitHub");
    }

    /// What v1.0.5 shipped: a binary that says macOS 11 with DuckDB built for macOS 26.
    #[test]
    fn cpp_built_for_a_newer_macos_stops_it() {
        let env = [("CPP_MACOS", "26.5")];
        Project::new().refuses_with(&env, "libduckdb.a is built for macOS 26.5, not 11.0");
    }

    #[test]
    fn cpp_built_for_an_older_macos_does_not() {
        let out = Project::new().release_with(&[], &[("CPP_MACOS", "10.13")]);
        assert!(out.status.success(), "{out:?}");
    }

    #[test]
    fn a_binary_for_another_macos_stops_it() {
        let project = Project::new();
        project.tool("otool", "echo ' cmd LC_BUILD_VERSION'; echo ' minos 26.0'");
        project.refuses("is for macOS '26.0', not 11.0");
    }

    #[test]
    fn a_homebrew_library_stops_it() {
        let library = "/opt/homebrew/lib/liblzma.5.dylib";
        Project::new().refuses_with(&[("LIBRARY", library)], library);
    }

    #[test]
    fn a_run_by_hand_refuses_a_published_release() {
        let workflow = workflow();
        let step = workflow["jobs"]["release"]["steps"][0].clone();
        assert_eq!(
            step["if"].as_str(),
            Some("github.event_name == 'workflow_dispatch'")
        );
        for (gh, goes_on) in [
            ("echo true", true),
            ("echo release not found >&2; exit 1", true),
            ("echo false", false),
            ("echo HTTP 502 >&2; exit 1", false),
        ] {
            let project = Project::new();
            project.tool("gh", gh);
            let out = project
                .command("bash")
                .args(["-e", "-c", step["run"].as_str().unwrap()])
                .env("TAG", TAG)
                .env("GITHUB_REPOSITORY", "denisotree/rowq")
                .output()
                .unwrap();
            assert_eq!(out.status.success(), goes_on, "{gh}: {out:?}");
        }
    }
}
