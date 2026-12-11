use flowreview::diagnostic::{Diagnostic, Problem};
use flowreview::model::{
    ContextId, Matcher, MatcherFields, Position, Profile, ProfileId, Role, Spec, StringMatcher,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

pub const PROFILES: &str = "\
toolchain: toolchain.json
profiles:
  phone: {platform: ios, language: ja, region: JP, text_size: AX3, launch: [--large-text], status_bar_time: 9:41}
  mac: {platform: macos, language: ja, region: JP, text_size: L}
";

pub const TOOLCHAIN: &str = r#"{"xcode": "27.2", "xcode_build": "27B52", "runtime": "iOS-27-2", "device": "iPhone-17-Pro"}"#;

pub fn profiles_with_tolerance(value: &str) -> String {
    let phone = "status_bar_time: 9:41}";
    assert_eq!(PROFILES.matches(phone).count(), 1);
    PROFILES.replace(
        phone,
        &format!("status_bar_time: 9:41, tolerance: {value}}}"),
    )
}

pub struct Flows {
    dir: PathBuf,
}

impl Flows {
    pub fn with(files: &[(&str, &str)]) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name = format!(
            "flows-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("profiles.yaml"), PROFILES).unwrap();
        fs::write(dir.join("toolchain.json"), TOOLCHAIN).unwrap();
        for (file, text) in files {
            fs::write(dir.join(file), text).unwrap();
        }
        Self { dir }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn file(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    pub fn load(&self) -> Spec {
        flowreview::spec::load(&self.dir).unwrap()
    }

    pub fn plan_digest(&self, profile: &str, context: Option<&str>) -> String {
        let mut command = Command::new(env!("CARGO_BIN_EXE_flowreview"));
        command
            .arg("plan")
            .arg(self.dir())
            .args(["--profile", profile]);
        if let Some(context) = context {
            command.args(["--context", context]);
        }
        let output = command.output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        flowreview::sha256::hex_digest(&output.stdout)
    }

    pub fn errors(&self) -> Vec<Diagnostic> {
        flowreview::spec::load(&self.dir).unwrap_err()
    }

    pub fn error_at(&self, file: &str, text: &str, token: &str, problem: Problem) -> Diagnostic {
        Diagnostic {
            file: self.file(file),
            position: Some(locate(text, token)),
            problem,
        }
    }
}

impl Drop for Flows {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

pub fn locate(text: &str, token: &str) -> Position {
    assert_eq!(
        text.matches(token).count(),
        1,
        "`{token}` must occur once in the fixture"
    );
    let offset = text.find(token).unwrap();
    let before = &text[..offset];
    let line = before.matches('\n').count() + 1;
    let column = before.rsplit('\n').next().unwrap().chars().count() + 1;
    Position {
        line: line as u64,
        column: column as u64,
    }
}

pub fn id(id: &str) -> Matcher {
    Matcher::try_from(MatcherFields {
        id: Some(StringMatcher::Exact(id.to_owned())),
        ..MatcherFields::default()
    })
    .unwrap()
}

pub fn labelled(role: Role, label: &str) -> Matcher {
    Matcher::try_from(MatcherFields {
        role: Some(role),
        label: Some(StringMatcher::Exact(label.to_owned())),
        ..MatcherFields::default()
    })
    .unwrap()
}

pub fn context<'a>(spec: &'a Spec, id: &str) -> &'a flowreview::model::Context {
    &spec.contexts[&ContextId::parse(id).unwrap()]
}

pub fn profile<'a>(spec: &'a Spec, id: &str) -> &'a Profile {
    &spec.profiles[&ProfileId::parse(id).unwrap()]
}
