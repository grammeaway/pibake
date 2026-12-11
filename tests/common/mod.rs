//! Helpers shared by the integration tests.
#![allow(dead_code)]

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::process::Command;

pub fn write(path: &Path, content: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

/// git isolated from the user's config (signing, hooks), so commits work anywhere.
pub fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

pub fn commit(repo: &Path, file: &str, content: &str) -> String {
    write(&repo.join(file), content);
    git(repo, &["add", "-A"]);
    git(repo, &["commit", "-q", "-m", file]);
    git(repo, &["rev-parse", "HEAD"])
}

/// Every path under the given top-level entries, with type, size, mtime and link target.
/// Symlinks are recorded, not followed.
pub fn fingerprint(dir: &Path, names: &[String]) -> Vec<String> {
    fn walk(path: &Path, root: &Path, out: &mut Vec<String>) {
        let meta = fs::symlink_metadata(path).unwrap();
        let link = fs::read_link(path).ok();
        out.push(format!(
            "{} {:?} {} {}.{} {:?}",
            path.strip_prefix(root).unwrap().display(),
            meta.file_type(),
            meta.len(),
            meta.mtime(),
            meta.mtime_nsec(),
            link
        ));
        if meta.is_dir() {
            let mut children: Vec<_> = fs::read_dir(path)
                .unwrap()
                .map(|e| e.unwrap().path())
                .collect();
            children.sort();
            for child in children {
                walk(&child, root, out);
            }
        }
    }
    let mut out = Vec::new();
    for name in names {
        walk(&dir.join(name), dir, &mut out);
    }
    out
}

pub fn all_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// `pibake.lock` and `pibake.package-lock.json` in `dir`, consistent with each other.
pub fn write_lock_files(dir: &Path, npm_lock: &serde_json::Value, git: Vec<pibake::lock::GitPin>) {
    use pibake::lock::{LOCK_FILE, Lock, NPM_LOCK_FILE, NodePin, NpmLockPin, PiPin, sha256_hex};
    let bytes = serde_json::to_vec_pretty(npm_lock).unwrap();
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join(NPM_LOCK_FILE), &bytes).unwrap();
    let lock = Lock {
        pi: PiPin {
            version: "1.3.0".into(),
            integrity: "sha512-pi".into(),
        },
        node: NodePin {
            version: "26.11.1".into(),
        },
        npm_lock: NpmLockPin {
            sha256: sha256_hex(&bytes),
        },
        git,
    };
    fs::write(dir.join(LOCK_FILE), lock.render()).unwrap();
}

/// An npm lock as `pibake lock` writes it: Pi, `pi-btw`, and esbuild with one optional
/// platform binary that no host installs.
pub fn sample_npm_lock() -> serde_json::Value {
    use pibake::lock::{ESBUILD_VERSION, PI_PACKAGE};
    serde_json::json!({
        "name": "pibake-stage",
        "lockfileVersion": 3,
        "packages": {
            "": {
                "name": "pibake-stage",
                "dependencies": {PI_PACKAGE: "1.3.0", "pi-btw": "0.8.0"},
                "devDependencies": {"esbuild": ESBUILD_VERSION},
            },
            format!("node_modules/{PI_PACKAGE}"): {"version": "1.3.0"},
            "node_modules/pi-btw": {"version": "0.8.0"},
            "node_modules/esbuild": {"version": ESBUILD_VERSION, "dev": true},
            "node_modules/@esbuild/aix-ppc64": {"version": ESBUILD_VERSION, "dev": true, "optional": true},
        },
    })
}

pub fn e2e_enabled() -> bool {
    if std::env::var_os("PIBAKE_E2E").is_none() {
        eprintln!("skipped: set PIBAKE_E2E=1");
        return false;
    }
    true
}

/// Runs the pibake binary in `dir`; panics with its output unless it exits as expected.
pub fn pibake(dir: &Path, args: &[&str], expect_success: bool) -> String {
    pibake_with(dir, args, &[], expect_success)
}

/// As `pibake`, with environment variables set.
pub fn pibake_with(
    dir: &Path,
    args: &[&str],
    envs: &[(&str, &std::ffi::OsStr)],
    expect_success: bool,
) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_pibake"))
        .args(args)
        .envs(envs.iter().copied())
        .current_dir(dir)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    assert_eq!(
        out.status.success(),
        expect_success,
        "pibake {args:?}:\n{stdout}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    stdout
}

pub fn bundled_launcher(stdout: &str) -> std::path::PathBuf {
    let line = stdout
        .lines()
        .find(|l| l.starts_with("bundled ") || l.starts_with("bundle up to date: "))
        .unwrap_or_else(|| panic!("no bundle path in:\n{stdout}"));
    std::path::PathBuf::from(line.rsplit(' ').next().unwrap())
}

/// highlight.js's `lib/index.js` (10.7.3 shape) registering `names`.
pub fn highlight_index_js(names: &[&str]) -> String {
    let mut s = String::from("var hljs = require('./core');\n\n");
    for n in names {
        s.push_str(&format!(
            "hljs.registerLanguage('{n}', require('./languages/{n}'));\n"
        ));
    }
    s.push_str("\nmodule.exports = hljs;\n");
    s
}

fn grammar_binding(name: &str) -> String {
    format!("lang_{}", name.replace('-', "_"))
}

/// Pi 1.3.0's `dist/utils/syntax-highlight.js` shape, registering `eager` at startup.
pub fn syntax_highlight_js(eager: &[&str]) -> String {
    let mut s = String::from("import hljs from \"highlight.js/lib/core.js\";\n");
    for n in eager {
        s.push_str(&format!(
            "import {} from \"highlight.js/lib/languages/{n}.js\";\n",
            grammar_binding(n)
        ));
    }
    s.push_str("import { decodeHtmlEntityAt } from \"./html.js\";\nconst eagerLanguages = {\n");
    for n in eager {
        s.push_str(&format!("    \"{n}\": {},\n", grammar_binding(n)));
    }
    s.push_str(
        "};\nfor (const [name, language] of Object.entries(eagerLanguages)) {\n    hljs.registerLanguage(name, language);\n}\nexport function loadAllHighlightLanguages() {\n    return import(\"highlight.js/lib/index.js\");\n}\nexport const decode = decodeHtmlEntityAt;\n",
    );
    s
}

pub const HIGHLIGHT_INDEX: &str = "node_modules/highlight.js/lib/index.js";
pub const SYNTAX_HIGHLIGHT: &str =
    "node_modules/@earendil-works/pi-coding-agent/dist/utils/syntax-highlight.js";

/// The two files `trim_highlight` rewrites, in a stage.
pub fn write_highlight_stage(stage: &Path, index: &[&str], eager: &[&str]) {
    write(
        &stage.join("node_modules/highlight.js/package.json"),
        r#"{"name": "highlight.js", "version": "10.7.3"}"#,
    );
    write(&stage.join(HIGHLIGHT_INDEX), &highlight_index_js(index));
    write(&stage.join(SYNTAX_HIGHLIGHT), &syntax_highlight_js(eager));
}

pub const PI_AI: &str = "node_modules/@earendil-works/pi-ai";
pub const BEDROCK: &str = "bedrock-converse-stream";
pub const BEDROCK_PROVIDER: &str = "node_modules/@earendil-works/pi-ai/dist/bedrock-provider.js";

fn api_factory(api: &str) -> String {
    format!("{}Api", api.replace('-', "_"))
}

/// The file `trim_apis` rewrites to leave `api` out.
pub fn api_file(api: &str) -> String {
    if api == BEDROCK {
        BEDROCK_PROVIDER.to_owned()
    } else {
        format!("{PI_AI}/dist/api/{api}.lazy.js")
    }
}

/// pi-ai 1.3.0's `api/<api>.lazy.js`, or `bedrock-provider.js` for Bedrock; `stubbed` as
/// `trim_apis` leaves it.
pub fn api_js(api: &str, stubbed: bool) -> String {
    let message = serde_json::Value::from(pibake::passes::left_out_message(api));
    if api == BEDROCK {
        let import = if stubbed {
            format!(
                "const stream = () => {{ throw new Error({message}); }};\nconst streamSimple = stream;"
            )
        } else {
            "import { stream, streamSimple } from \"./api/bedrock-converse-stream.js\";".to_owned()
        };
        return format!(
            "{import}\nexport const bedrockProviderModule = {{\n    stream,\n    streamSimple,\n}};\n//# sourceMappingURL=bedrock-provider.js.map"
        );
    }
    let loader = if stubbed {
        format!("() => Promise.reject(new Error({message}))")
    } else {
        format!("() => import(\"./{api}.js\")")
    };
    format!(
        "import {{ lazyApi }} from \"./lazy.js\";\nexport const {} = () => lazyApi({loader});\n//# sourceMappingURL={api}.lazy.js.map",
        api_factory(api)
    )
}

/// pi-ai 1.3.0's `compat.js` registering `apis`.
pub fn compat_js(apis: &[&str]) -> String {
    let mut s = String::from("export * from \"./index.js\";\n");
    for api in apis {
        s.push_str(&format!(
            "import {{ {} }} from \"./api/{api}.lazy.js\";\n",
            api_factory(api)
        ));
    }
    s.push_str("const apiProviderRegistry = new Map();\nconst BUILTIN_APIS = [\n");
    for api in apis {
        s.push_str(&format!("    [\"{api}\", {}()],\n", api_factory(api)));
    }
    s.push_str("];\nexport function registerBuiltInApiProviders() {}\n");
    s
}

/// A pi-ai with `apis` in compat's registry and a catalog of `providers` (`id`, its models' APIs).
pub fn write_apis_stage(stage: &Path, apis: &[&str], providers: &[(&str, &[&str])]) {
    write(
        &stage.join(PI_AI).join("package.json"),
        r#"{"name": "@earendil-works/pi-ai", "version": "1.3.0"}"#,
    );
    write(&stage.join(PI_AI).join("dist/compat.js"), &compat_js(apis));
    for api in apis {
        write(&stage.join(api_file(api)), &api_js(api, false));
    }
    let data = stage.join(PI_AI).join("dist/providers/data");
    write(
        &data.join(".manifest.json"),
        r#"{"generatedAt": "2026-10-16"}"#,
    );
    for (provider, model_apis) in providers {
        let mut catalog = serde_json::Map::new();
        // As pi-ai's classifier-only providers: a model whose API is not a stream API.
        let classifier = format!("{provider}-classify");
        catalog.insert(
            "system-one".into(),
            serde_json::json!({ classifier.clone(): { "id": classifier, "provider": provider, "api": "system-one", "type": "classifier" } }),
        );
        for (i, api) in model_apis.iter().enumerate() {
            let id = format!("{provider}-m{i}");
            catalog.insert(
                api.to_string(),
                serde_json::json!({ id.clone(): { "id": id, "provider": provider, "api": api, "type": "chat" } }),
            );
        }
        write(
            &data.join(format!("{provider}.json")),
            &serde_json::Value::Object(catalog).to_string(),
        );
    }
}

pub fn no_setup(dir: &Path) -> pibake::passes::Setup {
    pibake::passes::Setup {
        agent_dir: dir.join("no-agent-dir"),
        extension_dirs: vec![],
    }
}

/// Every file `snapshot_safety` rewrites, in Pi 1.3.0's shapes (each site's statement as Pi and
/// its dependencies write it, used only inside functions), with each package's `package.json`.
pub fn write_snapshot_stage(stage: &Path) {
    let pi = format!("node_modules/{}", pibake::lock::PI_PACKAGE);
    let files = [
        (
            format!("{pi}/dist/core/timings.js"),
            "const ENABLED = process.env.PI_TIMING === \"1\";\nexport function time() {\n    if (!ENABLED)\n        return;\n}\n",
        ),
        (
            format!("{pi}/dist/utils/tools-manager.js"),
            "import { APP_NAME, getBinDir } from \"../config.js\";\nconst TOOLS_DIR = getBinDir();\nexport function toolPath(name) {\n    return `${TOOLS_DIR}/${name}`;\n}\n",
        ),
        (
            format!("{pi}/dist/modes/interactive/components/easter-egg-3d.js"),
            "const segmenter = new Intl.Segmenter();\nexport function cells(text) {\n    return [...segmenter.segment(text)].length;\n}\n",
        ),
        (
            "node_modules/@earendil-works/pi-tui/dist/utils.js".into(),
            "const graphemeSegmenter = new Intl.Segmenter(undefined, { granularity: \"grapheme\" });\nconst wordSegmenter = new Intl.Segmenter(undefined, { granularity: \"word\" });\nexport function getGraphemeSegmenter() {\n    return graphemeSegmenter;\n}\nexport function getWordSegmenter() {\n    return wordSegmenter;\n}\n",
        ),
        (
            "node_modules/@earendil-works/pi-ai/dist/auth/oauth/anthropic.js".into(),
            "import { getProviderEnvValue } from \"../../utils/provider-env.js\";\nconst CALLBACK_HOST = getProviderEnvValue(\"PI_OAUTH_CALLBACK_HOST\") || \"127.0.0.1\";\nexport function host() {\n    return CALLBACK_HOST;\n}\n",
        ),
        (
            "node_modules/@earendil-works/pi-ai/dist/auth/oauth/openai-chatgpt.js".into(),
            "import { getProviderEnvValue } from \"../../utils/provider-env.js\";\nconst CALLBACK_HOST = getProviderEnvValue(\"PI_OAUTH_CALLBACK_HOST\") || \"127.0.0.1\";\nexport function host() {\n    return CALLBACK_HOST;\n}\n",
        ),
        (
            "node_modules/grok-mermaid/dist/width.js".into(),
            "const segmenter = new Intl.Segmenter('en', { granularity: 'grapheme' });\nexport function width(s) {\n    for (const { segment } of segmenter.segment(s))\n        void segment;\n}\n",
        ),
        (
            "node_modules/chalk/source/vendor/supports-color/index.js".into(),
            "import process from 'node:process';\nimport tty from 'node:tty';\n\nfunction hasFlag(flag, argv = process.argv) {\n\treturn argv.includes(flag);\n}\n\nlet flagForceColor;\nif (\n\thasFlag('no-color')\n\t|| hasFlag('no-colors')\n\t|| hasFlag('color=false')\n\t|| hasFlag('color=never')\n) {\n\tflagForceColor = 0;\n} else if (\n\thasFlag('color')\n\t|| hasFlag('colors')\n\t|| hasFlag('color=true')\n\t|| hasFlag('color=always')\n) {\n\tflagForceColor = 1;\n}\n\nexport function createSupportsColor(stream) {\n\treturn flagForceColor ?? (stream.isTTY ? {level: 1} : false);\n}\n\nconst supportsColor = {\n\tstdout: createSupportsColor({isTTY: tty.isatty(1)}),\n\tstderr: createSupportsColor({isTTY: tty.isatty(2)}),\n};\n\nexport default supportsColor;\n",
        ),
        (
            "node_modules/chalk/source/index.js".into(),
            "import supportsColor from '#supports-color';\n\nconst {stdout: stdoutColor, stderr: stderrColor} = supportsColor;\n\nfunction createChalk(options) {\n\treturn {level: options?.level ?? (stdoutColor ? stdoutColor.level : 0)};\n}\n\nconst chalk = createChalk();\nexport const chalkStderr = createChalk({level: stderrColor ? stderrColor.level : 0});\n\nexport {\n\tstdoutColor as supportsColor,\n\tstderrColor as supportsColorStderr,\n};\n\nexport default chalk;\n",
        ),
    ];
    for (rel, text) in &files {
        write(&stage.join(rel), text);
    }
    for package in [
        pi.as_str(),
        "node_modules/@earendil-works/pi-tui",
        "node_modules/@earendil-works/pi-ai",
        "node_modules/@earendil-works/pi-codemode",
        "node_modules/grok-mermaid",
        "node_modules/chalk",
    ] {
        write(&stage.join(package).join("package.json"), "{}");
    }
    write(
        &stage.join(&pi).join("package.json"),
        r#"{"version": "1.3.0"}"#,
    );
}
