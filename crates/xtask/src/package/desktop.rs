//! Desktop packaging staging generators (`macos-app`, `linux-appdir`, `windows-wix`).

use std::fs;
use std::path::{Path, PathBuf};

use super::{PackageArgs, PackageReport, PackageTarget, probe_command_exists, xml_escape};

/// Generates a macOS `<AppName>.app/Contents/{Info.plist,MacOS/,Resources/}` bundle layout.
pub(crate) fn stage_macos_app(
    root: &Path,
    out_dir: &Path,
    args: &PackageArgs,
) -> Result<PackageReport, String> {
    let app_bundle = out_dir.join(format!("{}.app", args.name));
    let contents = app_bundle.join("Contents");
    let macos_dir = contents.join("MacOS");
    let resources_dir = contents.join("Resources");
    let plist_path = contents.join("Info.plist");

    let plist_xml = render_macos_info_plist(args);
    let mut generated = vec![plist_path.clone(), macos_dir.clone(), resources_dir.clone()];

    let release_bin = root.join("target").join("release").join(&args.bin);
    let staged_bin = macos_dir.join(&args.bin);

    if !args.dry_run {
        fs::create_dir_all(&macos_dir)
            .map_err(|e| format!("创建 `{}` 失败: {e}", macos_dir.display()))?;
        fs::create_dir_all(&resources_dir)
            .map_err(|e| format!("创建 `{}` 失败: {e}", resources_dir.display()))?;
        fs::write(&plist_path, plist_xml)
            .map_err(|e| format!("写入 `{}` 失败: {e}", plist_path.display()))?;
        if release_bin.is_file() {
            fs::copy(&release_bin, &staged_bin)
                .map_err(|e| format!("复制可执行文件 `{}` 失败: {e}", release_bin.display()))?;
            generated.push(staged_bin);
        }
    }

    let (has_codesign, codesign_detail) = probe_command_exists("codesign", "--version");
    let sdk_checks = vec![("codesign".to_string(), has_codesign, codesign_detail)];
    let next_steps = vec![
        format!("cargo build --release --bin {}", args.bin),
        format!(
            "cp target/release/{} \"{}/Contents/MacOS/{}\"",
            args.bin,
            app_bundle.display(),
            args.bin
        ),
        format!(
            "codesign --force --deep --options runtime --sign - \"{}\"",
            app_bundle.display()
        ),
    ];

    Ok(PackageReport {
        target: PackageTarget::MacosApp,
        output_path: app_bundle,
        generated_files: generated,
        sdk_checks,
        next_steps,
        dry_run: args.dry_run,
    })
}

pub(crate) fn render_macos_info_plist(args: &PackageArgs) -> String {
    let name = xml_escape(&args.name);
    let bin = xml_escape(&args.bin);
    let bundle_id = xml_escape(&args.bundle_id);
    let version = xml_escape(&args.version);

    let url_types = match &args.scheme {
        Some(scheme) => {
            let esc = xml_escape(scheme);
            format!(
                "\t<key>CFBundleURLTypes</key>\n\
                 \t<array>\n\
                 \t\t<dict>\n\
                 \t\t\t<key>CFBundleURLName</key>\n\
                 \t\t\t<string>{bundle_id}</string>\n\
                 \t\t\t<key>CFBundleURLSchemes</key>\n\
                 \t\t\t<array>\n\
                 \t\t\t\t<string>{esc}</string>\n\
                 \t\t\t</array>\n\
                 \t\t</dict>\n\
                 \t</array>\n"
            )
        }
        None => String::new(),
    };

    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
         \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
         \t<key>CFBundleName</key>\n\
         \t<string>{name}</string>\n\
         \t<key>CFBundleDisplayName</key>\n\
         \t<string>{name}</string>\n\
         \t<key>CFBundleExecutable</key>\n\
         \t<string>{bin}</string>\n\
         \t<key>CFBundleIdentifier</key>\n\
         \t<string>{bundle_id}</string>\n\
         \t<key>CFBundleShortVersionString</key>\n\
         \t<string>{version}</string>\n\
         \t<key>CFBundleVersion</key>\n\
         \t<string>{version}</string>\n\
         \t<key>CFBundlePackageType</key>\n\
         \t<string>APPL</string>\n\
         \t<key>NSHighResolutionCapable</key>\n\
         \t<true/>\n\
         {url_types}\
         </dict>\n\
         </plist>\n"
    )
}

/// Generates a Linux `<AppName>.AppDir/{AppRun,<bin>.desktop,usr/bin/}` staging layout.
pub(crate) fn stage_linux_appdir(
    root: &Path,
    out_dir: &Path,
    args: &PackageArgs,
) -> Result<PackageReport, String> {
    let app_dir = out_dir.join(format!("{}.AppDir", args.name));
    let usr_bin = app_dir.join("usr").join("bin");
    let app_run = app_dir.join("AppRun");
    let desktop_file = app_dir.join(format!("{}.desktop", args.bin));

    let app_run_script = format!(
        "#!/bin/sh\n\
         set -eu\n\
         HERE=\"$(dirname \"$(readlink -f \"$0\")\")\"\n\
         exec \"$HERE/usr/bin/{}\" \"$@\"\n",
        args.bin
    );
    let desktop_entry = render_linux_desktop_entry(args);

    let mut generated = vec![app_run.clone(), desktop_file.clone(), usr_bin.clone()];
    let release_bin = root.join("target").join("release").join(&args.bin);
    let staged_bin = usr_bin.join(&args.bin);

    if !args.dry_run {
        fs::create_dir_all(&usr_bin)
            .map_err(|e| format!("创建 `{}` 失败: {e}", usr_bin.display()))?;
        fs::write(&app_run, app_run_script)
            .map_err(|e| format!("写入 `{}` 失败: {e}", app_run.display()))?;
        set_executable_mode(&app_run)?;
        fs::write(&desktop_file, desktop_entry)
            .map_err(|e| format!("写入 `{}` 失败: {e}", desktop_file.display()))?;
        if release_bin.is_file() {
            fs::copy(&release_bin, &staged_bin)
                .map_err(|e| format!("复制可执行文件 `{}` 失败: {e}", release_bin.display()))?;
            set_executable_mode(&staged_bin)?;
            generated.push(staged_bin);
        }
    }

    let (has_appimagetool, tool_detail) = probe_command_exists("appimagetool", "--version");
    let sdk_checks = vec![("appimagetool".to_string(), has_appimagetool, tool_detail)];
    let next_steps = vec![
        format!("cargo build --release --bin {}", args.bin),
        format!(
            "cp target/release/{} \"{}/usr/bin/{}\"",
            args.bin,
            app_dir.display(),
            args.bin
        ),
        format!(
            "appimagetool \"{}\" \"{}-{}-x86_64.AppImage\"",
            app_dir.display(),
            args.name,
            args.version
        ),
    ];

    Ok(PackageReport {
        target: PackageTarget::LinuxAppDir,
        output_path: app_dir,
        generated_files: generated,
        sdk_checks,
        next_steps,
        dry_run: args.dry_run,
    })
}

pub(crate) fn render_linux_desktop_entry(args: &PackageArgs) -> String {
    let exec_line = if args.scheme.is_some() {
        format!("Exec={} %u", args.bin)
    } else {
        format!("Exec={}", args.bin)
    };
    let mime_line = match &args.scheme {
        Some(scheme) => format!("MimeType=x-scheme-handler/{scheme};\n"),
        None => String::new(),
    };

    format!(
        "[Desktop Entry]\n\
         Version=1.5\n\
         Type=Application\n\
         Name={name}\n\
         {exec_line}\n\
         Icon={bin}\n\
         Terminal=false\n\
         Categories=Utility;\n\
         X-AppImage-Version={version}\n\
         X-Bundle-Identifier={bundle_id}\n\
         {mime_line}",
        name = args.name,
        bin = args.bin,
        version = args.version,
        bundle_id = args.bundle_id,
    )
}

#[cfg(unix)]
fn set_executable_mode(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let perms = fs::Permissions::from_mode(0o755);
    fs::set_permissions(path, perms)
        .map_err(|e| format!("设置可执行权限 `{}` 失败: {e}", path.display()))
}

#[cfg(not(unix))]
fn set_executable_mode(_path: &Path) -> Result<(), String> {
    Ok(())
}

/// Generates a WiX v4 `<AppName>.wxs` installer manifest.
pub(crate) fn stage_windows_wix(
    _root: &Path,
    out_dir: &Path,
    args: &PackageArgs,
) -> Result<PackageReport, String> {
    let wxs_path: PathBuf = out_dir.join(format!("{}.wxs", args.name));
    let wxs_xml = render_windows_wix(args);

    if !args.dry_run {
        fs::create_dir_all(out_dir)
            .map_err(|e| format!("创建 `{}` 失败: {e}", out_dir.display()))?;
        fs::write(&wxs_path, wxs_xml)
            .map_err(|e| format!("写入 `{}` 失败: {e}", wxs_path.display()))?;
    }

    let (has_wix, wix_detail) = probe_command_exists("wix", "--version");
    let sdk_checks = vec![("wix".to_string(), has_wix, wix_detail)];
    let next_steps = vec![
        format!(
            "cargo build --release --target x86_64-pc-windows-msvc --bin {}",
            args.bin
        ),
        format!(
            "wix build \"{}\" -d BinDir=target\\x86_64-pc-windows-msvc\\release -o \"{}-{}.msi\"",
            wxs_path.display(),
            args.name,
            args.version
        ),
    ];

    Ok(PackageReport {
        target: PackageTarget::WindowsWix,
        output_path: wxs_path.clone(),
        generated_files: vec![wxs_path],
        sdk_checks,
        next_steps,
        dry_run: args.dry_run,
    })
}

/// Derives a deterministic RFC 4122 v5-like UUID string from `bundle_id` using zero deps.
fn deterministic_upgrade_guid(bundle_id: &str) -> String {
    let mut h1: u64 = 0xcbf29ce484222325;
    let mut h2: u64 = 0x84222325cbf29ce4;
    for b in bundle_id.as_bytes() {
        h1 ^= u64::from(*b);
        h1 = h1.wrapping_mul(0x100000001b3);
        h2 = h2.wrapping_mul(0x100000001b3) ^ u64::from(*b);
    }
    let bytes = [
        (h1 >> 56) as u8,
        (h1 >> 48) as u8,
        (h1 >> 40) as u8,
        (h1 >> 32) as u8,
        (h1 >> 24) as u8,
        (h1 >> 16) as u8,
        (((h1 >> 8) as u8) & 0x0f) | 0x50,
        h1 as u8,
        (((h2 >> 56) as u8) & 0x3f) | 0x80,
        (h2 >> 48) as u8,
        (h2 >> 40) as u8,
        (h2 >> 32) as u8,
        (h2 >> 24) as u8,
        (h2 >> 16) as u8,
        (h2 >> 8) as u8,
        h2 as u8,
    ];
    format!(
        "{:02X}{:02X}{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15]
    )
}

pub(crate) fn render_windows_wix(args: &PackageArgs) -> String {
    let name = xml_escape(&args.name);
    let bin = xml_escape(&args.bin);
    let bundle_id = xml_escape(&args.bundle_id);
    // WiX MSI Version requires numeric MAJOR.MINOR.PATCH without prerelease tag.
    let msi_version = args.version.split('-').next().unwrap_or(&args.version);
    let upgrade_guid = deterministic_upgrade_guid(&args.bundle_id);

    let scheme_block = match &args.scheme {
        Some(scheme) => {
            let esc = xml_escape(scheme);
            format!(
                "          <RegistryKey Root=\"HKCR\" Key=\"{esc}\">\n\
                 \x20           <RegistryValue Type=\"string\" Value=\"URL:{name} Protocol\" />\n\
                 \x20           <RegistryValue Name=\"URL Protocol\" Type=\"string\" Value=\"\" />\n\
                 \x20           <RegistryKey Key=\"shell\\open\\command\">\n\
                 \x20             <RegistryValue Type=\"string\" Value=\"&quot;[INSTALLFOLDER]{bin}.exe&quot; &quot;%1&quot;\" />\n\
                 \x20           </RegistryKey>\n\
                 \x20         </RegistryKey>\n"
            )
        }
        None => String::new(),
    };

    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!-- Generated by ironside-xtask (SemVer: {semver}, BundleId: {bundle_id}) -->\n\
         <Wix xmlns=\"http://wixtoolset.org/schemas/v4/wxs\">\n\
         \x20 <Package Name=\"{name}\" Manufacturer=\"Ironside\" Version=\"{msi_version}\" UpgradeCode=\"{upgrade_guid}\">\n\
         \x20   <MajorUpgrade DowngradeErrorMessage=\"A newer version of {name} is already installed.\" />\n\
         \x20   <MediaTemplate EmbedCab=\"yes\" />\n\
         \x20   <StandardDirectory Id=\"ProgramFiles64Folder\">\n\
         \x20     <Directory Id=\"INSTALLFOLDER\" Name=\"{name}\">\n\
         \x20       <Component Id=\"MainExecutable\" Guid=\"*\">\n\
         \x20         <File Id=\"AppBinary\" Source=\"$(var.BinDir)\\{bin}.exe\" KeyPath=\"yes\" />\n\
         {scheme_block}\
         \x20       </Component>\n\
         \x20     </Directory>\n\
         \x20   </StandardDirectory>\n\
         \x20   <Feature Id=\"Main\" Title=\"{name}\" Level=\"1\">\n\
         \x20     <ComponentRef Id=\"MainExecutable\" />\n\
         \x20   </Feature>\n\
         \x20 </Package>\n\
         </Wix>\n",
        semver = xml_escape(&args.version),
    )
}
