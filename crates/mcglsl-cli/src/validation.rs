//! Translate the Minecraft inventory into concrete library validation requests.

use std::collections::{BTreeMap, HashMap};
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use mcglsl::{
    parse, validate_pipeline, validate_stage, Category, Diagnostic, FsResolver, ImportRequest,
    IncludeResolver, McVersion, MemoryResolver, ParseOptions, PipelineBindings, ResolvedInclude,
    StageSource, ValidationBackend, ValidationContext, ValidationOptions, ValidationResult,
};
use serde_json::{json, Value};

use crate::{diag_json, read, report_diags, Args};

pub(crate) fn resource_id(path: &str) -> Option<String> {
    let rest = path
        .strip_prefix("assets/")
        .or_else(|| path.split_once("/assets/").map(|(_, rest)| rest));
    if let Some((namespace, rel)) = rest.and_then(|p| p.split_once('/')) {
        return Some(format!("{namespace}:{rel}"));
    }
    let at = path.find("shaders/")?;
    Some(format!("minecraft:{}", &path[at..]))
}

struct Variant {
    name: String,
    backend: ValidationBackend,
    defines: Vec<(String, Option<String>)>,
}

fn object_defines(value: &Value) -> impl Iterator<Item = (String, Option<String>)> + '_ {
    value
        .as_object()
        .into_iter()
        .flatten()
        .map(|(key, val)| (key.clone(), val.as_str().map(str::to_owned)))
}

fn variants(data: &Value, row: &Value) -> Result<Vec<Variant>, String> {
    let mut out = Vec::new();
    let id = row["id"].as_str().unwrap_or("standalone");
    for backend in data["backends"].as_array().into_iter().flatten() {
        let (kind, label) = match backend["id"].as_str() {
            Some("opengl") => (ValidationBackend::OpenGl, "opengl"),
            Some("vulkan") => (ValidationBackend::Vulkan, "vulkan"),
            _ => continue,
        };
        let base: BTreeMap<_, _> = object_defines(&backend["global_defines"])
            .chain(object_defines(&row["defines"]))
            .collect();
        let conditional: Vec<_> = object_defines(&backend["conditional_global_defines"])
            .map(|(key, _)| key)
            .collect();
        if conditional.len() > 10 {
            return Err(format!(
                "{id}/{label} has too many conditional defines to enumerate"
            ));
        }
        for mask in 0..1usize << conditional.len() {
            let mut defines = base.clone();
            let mut flags = Vec::new();
            for (i, name) in conditional.iter().enumerate() {
                if mask & (1 << i) != 0 {
                    defines.insert(name.clone(), None);
                    flags.push(name.as_str());
                }
            }
            let mut name = format!("{id}/{label}");
            if !flags.is_empty() {
                name.push_str(&format!("+{}", flags.join("+")));
            }
            out.push(Variant {
                name,
                backend: kind,
                defines: defines.into_iter().collect(),
            });
        }
    }
    if out.is_empty() {
        return Err(format!("{id} has no supported backend"));
    }
    Ok(out)
}

fn bindings(row: &Value) -> PipelineBindings {
    PipelineBindings {
        attributes: row["external_names"]["attributes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
        resources: object_defines(&row["configured_resources"])
            .filter_map(|(name, ty)| Some((name, ty?)))
            .collect(),
    }
}

fn context<'a>(
    variant: &'a Variant,
    mc: &'a McVersion,
    resolver: &'a dyn IncludeResolver,
) -> ValidationContext<'a> {
    ValidationContext {
        name: &variant.name,
        minecraft: mc,
        backend: variant.backend,
        defines: &variant.defines,
        resolver,
    }
}

struct PackResolver {
    pack: Option<FsResolver>,
    vanilla: FsResolver,
}

impl PackResolver {
    fn stage_path(&self, id: &str) -> Option<PathBuf> {
        self.pack
            .as_ref()
            .and_then(|p| p.path_of(id))
            .filter(|p| p.is_file())
            .or_else(|| self.vanilla.path_of(id))
    }
}

impl IncludeResolver for PackResolver {
    fn resolve(&self, req: &ImportRequest<'_>) -> Result<ResolvedInclude, String> {
        let id = mcglsl::resolve::resolve_id(req)?;
        let (_, path) = id.split_once(':').ok_or("missing resource namespace")?;
        if !Path::new(path)
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
        {
            return Err(format!("invalid include resource path `{path}`"));
        }
        if let Some(pack) = &self.pack {
            if pack.path_of(&id).is_some_and(|p| p.exists()) {
                return pack.resolve(req);
            }
        }
        self.vanilla.resolve(req)
    }
}

pub(crate) fn command(args: &Args) -> Result<ExitCode, String> {
    let path = args.pos.get(1).ok_or("validate: missing <file>")?;
    let src = read(path)?;
    let version = args
        .get("--version")
        .or_else(|| args.get("--mc-version"))
        .map(str::parse::<McVersion>)
        .transpose()?;
    if version.is_none() && (args.has("--context") || args.has("--pack")) {
        return Err("validate: --context and --pack require --version".into());
    }
    if args.has("--context") && args.has("--pack") {
        return Err("validate: choose either --context or --pack".into());
    }
    let mut opts = ParseOptions::for_path(path);
    opts.minecraft = version.clone();
    let parsed = match parse(&src, &opts) {
        Ok(shader) => shader,
        Err(d) => {
            report_diags(&d.0, args.has("--json"));
            return Ok(ExitCode::FAILURE);
        }
    };
    let Some(mc) = version else {
        let diagnostics = mcglsl::validate(
            &parsed,
            &ValidationOptions {
                check_undeclared: true,
                ..Default::default()
            },
        );
        report_diags(&diagnostics, args.has("--json"));
        return Ok(if diagnostics.iter().any(Diagnostic::is_error) {
            ExitCode::FAILURE
        } else if diagnostics
            .iter()
            .any(|d| d.code == "validation-incomplete")
        {
            ExitCode::from(2)
        } else {
            ExitCode::SUCCESS
        });
    };

    let data_path =
        Path::new(args.get("--data").unwrap_or("data/minecraft")).join(format!("{mc}.json"));
    let data: Value = serde_json::from_str(&read(&data_path.to_string_lossy())?)
        .map_err(|e| format!("{}: {e}", data_path.display()))?;
    let vanilla = Path::new(args.get("--corpus").unwrap_or("vanilla-shaders/vanilla"))
        .join(format!("v{}", mc.to_string().replace('.', "-")));
    let resolver = PackResolver {
        pack: args
            .get("--pack")
            .map(FsResolver::for_pack)
            .transpose()
            .map_err(|e| format!("cannot open resource pack: {e}"))?,
        vanilla: FsResolver::minecraft_dir(vanilla),
    };
    let id = resource_id(path).unwrap_or_else(|| {
        format!(
            "minecraft:shaders/core/{}",
            Path::new(path)
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
        )
    });
    let rows = data["contexts"]
        .as_array()
        .ok_or("missing Minecraft context inventory")?;
    let selected: Vec<_> = if let Some(requested) = args.get("--context") {
        vec![rows
            .iter()
            .find(|row| row["id"] == requested)
            .ok_or_else(|| format!("unknown context `{requested}` for Minecraft {mc}"))?]
    } else {
        rows.iter()
            .filter(|row| {
                stage_id(row, "vertex").as_deref() == Some(&id)
                    || stage_id(row, "fragment").as_deref() == Some(&id)
            })
            .collect()
    };
    let mut diagnostics = Vec::new();
    let mut complete = true;
    if selected.is_empty() {
        let input = StageSource {
            id: &id,
            shader: &parsed,
            source: &src,
        };
        for variant in variants(&data, &Value::Null)? {
            let result = validate_stage(input, &context(&variant, &mc, &resolver));
            complete &= result.checked;
            diagnostics.extend(result.diagnostics);
        }
    }
    for row in selected {
        let (key, counterpart) = match parsed.kind {
            mcglsl::SourceKind::Stage(mcglsl::ShaderStage::Vertex) => ("vertex", "fragment"),
            mcglsl::SourceKind::Stage(mcglsl::ShaderStage::Fragment) => ("fragment", "vertex"),
            _ => {
                return Err(
                    "a Minecraft pipeline context requires a vertex or fragment stage".into(),
                )
            }
        };
        let stage_id = stage_id(row, key).ok_or("context is missing the selected stage")?;
        let other_id =
            self::stage_id(row, counterpart).ok_or("context is missing its counterpart stage")?;
        let other_path = resolver
            .stage_path(&other_id)
            .ok_or("no path for the counterpart stage")?;
        let other_text = read(&other_path.to_string_lossy())?;
        let other =
            parse(&other_text, &ParseOptions::for_path(&other_id)).map_err(|d| d.to_string())?;
        let supplied = StageSource {
            id: &stage_id,
            shader: &parsed,
            source: &src,
        };
        let other = StageSource {
            id: &other_id,
            shader: &other,
            source: &other_text,
        };
        let (v, f) = if key == "vertex" {
            (supplied, other)
        } else {
            (other, supplied)
        };
        let bindings = bindings(row);
        for variant in variants(&data, row)? {
            let result = validate_pipeline(v, f, &context(&variant, &mc, &resolver), &bindings);
            complete &= result.checked;
            diagnostics.extend(result.diagnostics);
        }
    }
    report_diags(&diagnostics, args.has("--json"));
    Ok(if diagnostics.iter().any(Diagnostic::is_error) {
        ExitCode::FAILURE
    } else if complete {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(2)
    })
}

fn stage_id(row: &Value, key: &str) -> Option<String> {
    resource_id(row[key].as_str()?)
}

fn outcome(result: ValidationResult) -> Value {
    let status = if result.has_errors() {
        "errors"
    } else if result.checked {
        "pass"
    } else {
        "incomplete"
    };
    json!({
        "status": status,
        "diagnostics": result.diagnostics.iter().map(diag_json).collect::<Vec<_>>(),
    })
}

pub(crate) fn run_corpus(
    rows: &[Value],
    data: &Value,
    mc: &McVersion,
    outputs: &[(String, HashMap<String, String>)],
    jobs: usize,
) -> Value {
    let resolvers: Vec<_> = outputs
        .iter()
        .map(|(_, files)| MemoryResolver {
            files: files.clone(),
        })
        .collect();
    let next = AtomicUsize::new(0);
    let results = Mutex::new(BTreeMap::new());
    std::thread::scope(|scope| {
        for _ in 0..jobs.max(1) {
            scope.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(row) = rows.get(i) else { break };
                let bindings = bindings(row);
                let mut report = Vec::new();
                let variants = match variants(data, row) {
                    Ok(variants) => variants,
                    Err(reason) => {
                        results.lock().unwrap().insert(i, json!({"id": row["id"], "skipped": reason}));
                        continue;
                    }
                };
                for variant in variants {
                    let mut artifacts = serde_json::Map::new();
                    for ((tag, sources), resolver) in outputs.iter().zip(&resolvers) {
                        let stage = |key| {
                            let id = stage_id(row, key).ok_or_else(|| format!("missing {key} stage path"))?;
                            let text = sources.get(&id).ok_or_else(|| format!("source {id} unavailable"))?;
                            let shader = parse(text, &ParseOptions::for_path(&id)).map_err(|d| d.to_string())?;
                            Ok::<_, String>((id, text, shader))
                        };
                        let evaluated = match (stage("vertex"), stage("fragment")) {
                            (Ok((vid, vt, vs)), Ok((fid, ft, fs))) => outcome(validate_pipeline(
                                StageSource { id: &vid, shader: &vs, source: vt },
                                StageSource { id: &fid, shader: &fs, source: ft },
                                &context(&variant, mc, resolver), &bindings,
                            )),
                            (Err(reason), _) | (_, Err(reason)) => json!({
                                "status": "incomplete",
                                "diagnostics": [diag_json(&Diagnostic::warning(Category::Unsupported, "validation-incomplete", reason))],
                            }),
                        };
                        artifacts.insert(tag.clone(), evaluated);
                    }
                    report.push(json!({"name": variant.name, "defines": variant.defines, "outputs": artifacts}));
                }
                results.lock().unwrap().insert(i, json!({"id": row["id"], "variants": report}));
            });
        }
    });
    let contexts: Vec<_> = results.into_inner().unwrap().into_values().collect();
    let mut counts: BTreeMap<String, BTreeMap<String, u64>> = BTreeMap::new();
    for context in &contexts {
        for variant in context["variants"].as_array().into_iter().flatten() {
            for (name, outcome) in variant["outputs"].as_object().into_iter().flatten() {
                let status = outcome["status"].as_str().unwrap();
                *counts
                    .entry(name.clone())
                    .or_default()
                    .entry(status.into())
                    .or_default() += 1;
            }
        }
    }
    json!({"enabled": true, "counts": counts, "contexts": contexts})
}

/// Cross-check the variant selected by the independent compiler harness, when run.
pub(crate) fn compiler_agreement(validation: &Value, compiler: &Value, mc: &McVersion) -> Value {
    let Some(compiled) = compiler["contexts"].as_array() else {
        return json!({"skipped": "independent compiler check was not run"});
    };
    let compiled: HashMap<_, _> = compiled
        .iter()
        .filter_map(|row| Some((row["id"].as_str()?, row)))
        .collect();
    let backend = if *mc >= McVersion(vec![26, 3]) {
        "vulkan"
    } else {
        "opengl"
    };
    let mut counts: BTreeMap<String, BTreeMap<&str, u64>> = BTreeMap::new();
    for row in validation["contexts"].as_array().into_iter().flatten() {
        let Some(id) = row["id"].as_str() else {
            continue;
        };
        let Some(compile) = compiled.get(id) else {
            continue;
        };
        let name = format!("{id}/{backend}");
        let Some(variant) = row["variants"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|variant| variant["name"] == name)
        else {
            continue;
        };
        for (output, result) in variant["outputs"].as_object().into_iter().flatten() {
            let ok = if output == "original" {
                &compile["original_ok"]
            } else {
                &compile[output]["ok"]
            };
            if ok == true {
                let status = match result["status"].as_str() {
                    Some("pass") => "agree",
                    Some("errors") => "validator_errors",
                    _ => "validation_incomplete",
                };
                *counts
                    .entry(output.clone())
                    .or_default()
                    .entry(status)
                    .or_default() += 1;
            }
        }
    }
    json!(counts)
}
