fn enable_android_localhost_cleartext() {
    let manifest_path = std::path::Path::new("gen/android/app/src/main/AndroidManifest.xml");
    println!("cargo:rerun-if-changed={}", manifest_path.display());
    let Ok(mut content) = std::fs::read_to_string(manifest_path) else {
        return;
    };
    if content.contains("android:usesCleartextTraffic=\"true\"") {
        return;
    }
    if content.contains("android:usesCleartextTraffic=\"${usesCleartextTraffic}\"") {
        content = content.replace(
            "android:usesCleartextTraffic=\"${usesCleartextTraffic}\"",
            "android:usesCleartextTraffic=\"true\"",
        );
    } else if content.contains("android:usesCleartextTraffic=\"false\"") {
        content = content.replace(
            "android:usesCleartextTraffic=\"false\"",
            "android:usesCleartextTraffic=\"true\"",
        );
    } else if content.contains("<application") {
        content = content.replace(
            "<application",
            "<application android:usesCleartextTraffic=\"true\"",
        );
    }
    let _ = std::fs::write(manifest_path, content);
}

fn main() {
    enable_android_localhost_cleartext();
    tauri_build::build()
}
