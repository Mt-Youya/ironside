//! Zero-dependency app packaging CLI (`cargo xtask package <target> ...`).

pub(crate) mod desktop;
pub(crate) mod mobile;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use crate::release::version::validate_semver;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PackageTarget {
    MacosApp,
    LinuxAppDir,
    WindowsWix,
    IosXcframework,
    AndroidAar,
    HarmonyosHar,
}

impl PackageTarget {
    pub(crate) fn parse(raw: &str) -> Result<Self, String> {
        match raw {
            "macos-app" => Ok(Self::MacosApp),
            "linux-appdir" => Ok(Self::LinuxAppDir),
            "windows-wix" => Ok(Self::WindowsWix),
            "ios-xcframework" => Ok(Self::IosXcframework),
            "android-aar" => Ok(Self::AndroidAar),
            "harmonyos-har" => Ok(Self::HarmonyosHar),
            other => Err(format!(
                "不支持的打包目标 `{other}`，可选值: macos-app | linux-appdir | windows-wix | ios-xcframework | android-aar | harmonyos-har"
            )),
        }
    }

    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::MacosApp => "macos-app",
            Self::LinuxAppDir => "linux-appdir",
            Self::WindowsWix => "windows-wix",
            Self::IosXcframework => "ios-xcframework",
            Self::AndroidAar => "android-aar",
            Self::HarmonyosHar => "harmonyos-har",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PackageArgs {
    pub(crate) target: PackageTarget,
    pub(crate) name: String,
    pub(crate) bin: String,
    pub(crate) version: String,
    pub(crate) out: Option<PathBuf>,
    pub(crate) bundle_id: String,
    pub(crate) scheme: Option<String>,
    pub(crate) dry_run: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PackageCommand {
    Help,
    Run(PackageArgs),
}

/// Summary returned after staging or dry-running a package target.
#[derive(Debug, Clone)]
pub(crate) struct PackageReport {
    pub(crate) target: PackageTarget,
    pub(crate) output_path: PathBuf,
    pub(crate) generated_files: Vec<PathBuf>,
    pub(crate) sdk_checks: Vec<(String, bool, String)>,
    pub(crate) next_steps: Vec<String>,
    pub(crate) dry_run: bool,
}

pub(crate) fn print_package_help() {
    println!(
        "Ironside 应用打包 CLI\n\n\
         用法:\n\
         \x20 cargo xtask package <target> --name <AppName> --bin <bin_name> --version <semver> [选项]\n\n\
         目标 (<target>):\n\
         \x20 macos-app        生成 macOS <AppName>.app Bundle 与 Info.plist\n\
         \x20 linux-appdir     生成 Linux <AppName>.AppDir (AppRun + .desktop + usr/bin)\n\
         \x20 windows-wix      生成 Windows WiX v4 安装器清单 <AppName>.wxs\n\
         \x20 ios-xcframework  生成 iOS XCFramework 打包工作目录与桥接头文件\n\
         \x20 android-aar      生成 Android AAR 打包工作目录（JNI + Manifest + Gradle）\n\
         \x20 harmonyos-har    生成 HarmonyOS HAR 打包工作目录（N-API + oh-package.json5）\n\n\
         选项:\n\
         \x20 --name <AppName>       应用显示名称（必填）\n\
         \x20 --bin <bin_name>       可执行/库产物名称（必填）\n\
         \x20 --version <semver>     SemVer 版本号（必填，如 0.6.0）\n\
         \x20 --out <dir>            输出目录（默认 target/package/<target>）\n\
         \x20 --bundle-id <id>       包标识（默认 ai.yundu.<appname>）\n\
         \x20 --scheme <url_scheme>  可选自定义 URL Scheme（如 ironside）\n\
         \x20 --dry-run              仅诚实校验参数与 SDK 环境并打印步骤，不写入文件"
    );
}

fn validate_safe_ident(field: &str, value: &str) -> Result<(), String> {
    if value.trim().is_empty() {
        return Err(format!("`{field}` 不能为空"));
    }
    if value.contains('/') || value.contains('\\') || value.contains("..") {
        return Err(format!("`{field}` 不能包含路径分隔符或 `..`: `{value}`"));
    }
    Ok(())
}

fn validate_scheme(scheme: &str) -> Result<(), String> {
    let mut chars = scheme.chars();
    let Some(first) = chars.next() else {
        return Err("`--scheme` 不能为空".to_string());
    };
    if !first.is_ascii_alphabetic()
        || !chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    {
        return Err(format!(
            "非法 URL Scheme `{scheme}`，必须以 ASCII 字母开头且仅含字母/数字/+/-/."
        ));
    }
    Ok(())
}

fn default_bundle_id(name: &str) -> String {
    let slug: String = name
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    let suffix = if slug.is_empty() { "app" } else { &slug };
    format!("ai.yundu.{suffix}")
}

pub(crate) fn parse_package_args(args: &[String]) -> Result<PackageCommand, String> {
    if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
        return Ok(PackageCommand::Help);
    }

    let target = PackageTarget::parse(&args[0])?;
    let mut name: Option<String> = None;
    let mut bin: Option<String> = None;
    let mut version: Option<String> = None;
    let mut out: Option<PathBuf> = None;
    let mut bundle_id: Option<String> = None;
    let mut scheme: Option<String> = None;
    let mut dry_run = false;

    let mut i = 1usize;
    while i < args.len() {
        match args[i].as_str() {
            "--dry-run" => {
                dry_run = true;
                i += 1;
            }
            "--name" => {
                let val = next_value(args, i, "--name")?;
                name = Some(val);
                i += 2;
            }
            "--bin" => {
                let val = next_value(args, i, "--bin")?;
                bin = Some(val);
                i += 2;
            }
            "--version" => {
                let val = next_value(args, i, "--version")?;
                version = Some(val);
                i += 2;
            }
            "--out" => {
                let val = next_value(args, i, "--out")?;
                out = Some(PathBuf::from(val));
                i += 2;
            }
            "--bundle-id" => {
                let val = next_value(args, i, "--bundle-id")?;
                bundle_id = Some(val);
                i += 2;
            }
            "--scheme" => {
                let val = next_value(args, i, "--scheme")?;
                validate_scheme(&val)?;
                scheme = Some(val);
                i += 2;
            }
            other => return Err(format!("未知选项或多余参数 `{other}`")),
        }
    }

    let name = name.ok_or_else(|| "缺少必填选项 `--name <AppName>`".to_string())?;
    let bin = bin.ok_or_else(|| "缺少必填选项 `--bin <bin_name>`".to_string())?;
    let version = version.ok_or_else(|| "缺少必填选项 `--version <semver>`".to_string())?;

    validate_safe_ident("--name", &name)?;
    validate_safe_ident("--bin", &bin)?;
    validate_semver(&version)?;

    let bundle_id = bundle_id.unwrap_or_else(|| default_bundle_id(&name));
    if bundle_id.trim().is_empty() {
        return Err("`--bundle-id` 不能为空".to_string());
    }

    Ok(PackageCommand::Run(PackageArgs {
        target,
        name,
        bin,
        version,
        out,
        bundle_id,
        scheme,
        dry_run,
    }))
}

fn next_value(args: &[String], flag_idx: usize, flag: &str) -> Result<String, String> {
    args.get(flag_idx + 1)
        .filter(|v| !v.starts_with("--"))
        .cloned()
        .ok_or_else(|| format!("选项 `{flag}` 缺少参数值"))
}

pub(crate) fn workspace_root() -> Result<PathBuf, String> {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let root = manifest_dir
        .parent()
        .and_then(Path::parent)
        .ok_or_else(|| "无法定位 workspace 根目录".to_string())?
        .to_path_buf();
    if !root.join("Cargo.toml").exists() {
        return Err(format!("根目录未找到 Cargo.toml: {}", root.display()));
    }
    Ok(root)
}

pub(crate) fn resolve_out_dir(root: &Path, args: &PackageArgs) -> PathBuf {
    args.out.clone().unwrap_or_else(|| {
        root.join("target")
            .join("package")
            .join(args.target.as_str())
    })
}

pub(crate) fn execute_package(root: &Path, args: &PackageArgs) -> Result<PackageReport, String> {
    let out_dir = resolve_out_dir(root, args);
    match args.target {
        PackageTarget::MacosApp => desktop::stage_macos_app(root, &out_dir, args),
        PackageTarget::LinuxAppDir => desktop::stage_linux_appdir(root, &out_dir, args),
        PackageTarget::WindowsWix => desktop::stage_windows_wix(root, &out_dir, args),
        PackageTarget::IosXcframework => mobile::stage_ios_xcframework(root, &out_dir, args),
        PackageTarget::AndroidAar => mobile::stage_android_aar(root, &out_dir, args),
        PackageTarget::HarmonyosHar => mobile::stage_harmonyos_har(root, &out_dir, args),
    }
}

pub(crate) fn run_package(args: &PackageArgs) -> Result<(), String> {
    let root = workspace_root()?;
    let report = execute_package(&root, args)?;

    println!(
        "=== Ironside 应用打包: {} ({}{}) ===",
        report.target.as_str(),
        args.name,
        if report.dry_run { " [DRY-RUN]" } else { "" }
    );
    println!("输出路径: {}", report.output_path.display());

    if !report.sdk_checks.is_empty() {
        println!("\n环境 / SDK 探测:");
        for (tool, ok, detail) in &report.sdk_checks {
            let status = if *ok { "OK  " } else { "MISS" };
            println!("  [{status}] {tool}: {detail}");
        }
    }

    if report.dry_run {
        println!(
            "\n[DRY-RUN] 计划生成 {} 个文件/目录（未写入磁盘）:",
            report.generated_files.len()
        );
    } else {
        println!("\n已生成 {} 个打包文件/目录:", report.generated_files.len());
    }
    for path in &report.generated_files {
        println!("  - {}", path.display());
    }

    if !report.next_steps.is_empty() {
        println!("\n后续构建与签名步骤:");
        for (idx, step) in report.next_steps.iter().enumerate() {
            println!("  {}. {step}", idx + 1);
        }
    }

    Ok(())
}

pub(crate) fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}

pub(crate) fn probe_command_exists(program: &str, version_arg: &str) -> (bool, String) {
    use std::process::{Command, Stdio};
    match Command::new(program)
        .arg(version_arg)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
    {
        Ok(out) if out.status.success() => {
            let first_line = String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .unwrap_or("available")
                .trim()
                .to_string();
            let detail = if first_line.is_empty() {
                "available".to_string()
            } else {
                first_line
            };
            (true, detail)
        }
        Ok(out) => (false, format!("exited with status {:?}", out.status.code())),
        Err(_) => (false, "not found in PATH".to_string()),
    }
}
