use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
};

use uuid::Uuid;

struct Instance(PathBuf);

impl Instance {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("kitsune test {}", Uuid::new_v4())))
    }

    fn init(&self, api_image: &str) -> Output {
        Command::new(env!("CARGO_BIN_EXE_kit"))
            .arg("init")
            .arg(&self.0)
            .args([
                "--api-image",
                api_image,
                "--web-image",
                "registry.example.test/kitsune-web:0.1.0",
                "--port",
                "53100",
            ])
            .output()
            .expect("run kit init")
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn init_writes_a_private_instance_and_preserves_existing_files() {
    let instance = Instance::new();
    let image = "registry.example.test/kitsune-api:0.1.0";
    let result = instance.init(image);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let files = ["kit.toml", "compose.yaml", ".env", ".gitignore"];
    let read = |name: &str| fs::read_to_string(instance.0.join(name)).expect("read instance file");
    let before = files.map(read);
    let environment = &before[2];
    let secret = environment
        .lines()
        .find_map(|line| line.strip_prefix("KIT_INSTANCE_DATABASE_PASSWORD="))
        .expect("generated secret");
    assert_eq!(secret.len(), 64);
    assert!(secret.bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert!(!String::from_utf8_lossy(&result.stdout).contains(secret));
    assert!(environment.contains("KIT_INSTANCE_PORT=53100"));
    assert!(environment.contains(image));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let metadata = fs::metadata(instance.0.join(".env")).unwrap();
        assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
    }

    let second = instance.init("another-api:0.2.0");
    assert!(!second.status.success());
    assert_eq!(before, files.map(read));
}

#[test]
fn init_rejects_invalid_image_without_creating_files() {
    let instance = Instance::new();
    let result = instance.init("kitsune-api:0.1.0\nOTHER=unsafe");
    assert!(!result.status.success());
    assert!(!instance.0.exists());
}
