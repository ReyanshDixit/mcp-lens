use std::{path::Path, process::Command};

#[test]
#[ignore = "requires Docker and access to the base images"]
fn docker_container_health_and_readiness() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let image = format!("mcp-lens:local-smoke-{}", std::process::id());
    let build = Command::new("docker")
        .args(["build", "-t", &image, "."])
        .current_dir(&root)
        .status()
        .expect("Docker build must start");
    assert!(build.success());
    let result = Command::new("bash")
        .args(["scripts/docker-smoke.sh", &image])
        .current_dir(&root)
        .status();
    let cleanup = Command::new("docker")
        .args(["image", "rm", &image])
        .status()
        .expect("Docker image cleanup must start");
    assert!(cleanup.success());
    assert!(result.expect("Docker smoke script must start").success());
}
