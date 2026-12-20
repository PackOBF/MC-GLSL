# Minecraft shader context JSON

Each `<version>.json` describes the default vanilla client with the corresponding Mojang version ID. See [Minecraft shader loading](../../docs/MINECRAFT_CONTEXT.md) for the extraction method, coverage, and preprocessor details.

## Version record

| Field | Meaning |
| --- | --- |
| `schema_version` | Schema revision, currently `1`. |
| `minecraft_version` | Version ID, for example `1.21.6` or `26.3`. |
| `artifact` | Mojang download URL and SHA-1 for the client JAR and, where applicable, official client mappings. The client also has an independently computed SHA-256. |
| `pack_version` | Resource-pack version from the JAR's `version.json`, expressed as integer `major` and `minor` components. A legacy integer becomes `{ "major": n, "minor": 0 }`. |
| `coverage` | `static_vanilla_inventory`. Entries are static compilation contexts for bundled assets, with runtime coverage measured separately. |
| `preprocessing` | Import syntax, path roots and namespace rules, ordering, deduplication, version policy, and injected line directives. The template in `import_line_mapping` uses literal LF characters in the decoded strings. |
| `backends` | Client backend choices, compiler paths, and applicable global definitions. OpenGL `minimum_context_version` describes the requested context, separate from source GLSL. `conditional_global_defines` maps each empty replacement macro to the device predicate controlling its presence. A missing `global_defines` field means no game-defined backend-wide replacements were observed. Compiler-provided built-ins are separate. |
| `shader_files` | Map from pack-relative resource paths to declared `glsl_version`, explicit `profile`, `effective_profile`, and literal `direct_include_candidates` in source order. GLSL 150 and 330 default to core. Both profile fields can be null, including on fragments without a version directive. An included file's version may affect the root through the separate import policy. |
| `contexts` | Array of core programs, render pipelines and post-chain passes. |
| `unreferenced_stage_files` | Vertex and fragment assets without a context in this inventory. They can still be referenced by custom assets. |
| `metadata_outside_shader_corpus` | Paths to the JAR's bundled post-effect descriptors outside `shaders/`. Pipeline builders and vertex formats are also extracted from classes where required. |
| `vertex_formats` | Map from Java format field to its ordered list of shader attribute names. |

All asset paths use `assets/<namespace>/...` with forward slashes. Corpus files omit `assets/minecraft/` under each version directory. The source dictionaries cover the bundled default namespace. A caller resolving customized packs uses the active pack stack with the namespace and path rules for the requested version.

## Context record

- `id` uniquely identifies a row within a version. Core IDs use the resource or pipeline name, with a field suffix to disambiguate duplicated pipeline locations. A post ID ends in `/pass/<zero-based index>`.
- `vertex` and `fragment` are stage paths into `shader_files`. `defines` maps macro names to exact GLSL replacement strings. A JSON null denotes an empty replacement list. An absent key denotes an undefined macro unless the selected backend or a source directive supplies it.
- `kind` is `core` or `post`. `source` is the configuration asset path or the qualified Java pipeline field. OIT records append the generated stage name to their source field. `pass_index` and, for legacy chains, `program_definition` locate post-pass metadata. `class_field_or_registration` traces legacy core entries to the registering class and resource name.
- `compile_trigger` records the expected static trigger. Values are `resource_reload`, `post_effect_use`, `render_type_use`, and `vanilla_only_startup`. This is independent of runtime coverage.
- `pipeline_location` gives the actual in-game resource ID used by a Java pipeline. `optional` identifies registration in the optional map. `registered_for_reload` identifies the surviving object in its registration map if multiple Java fields use one location. Older overwritten objects can be used by runtime render types and remain in the data. `duplicate_pipeline_location` marks entries whose ID required disambiguation.
- `vertex_bindings` maps stringified integer buffer slots to `{ "format": ..., "attributes": [...] }`. In 1.21.1, post programs obtain attributes from JSON, so use `external_names.attributes` there.
- `bind_group_layouts` records the named Java layouts on the pipeline where present. `configured_resources` maps Java or JSON shader resource names to their declared resource kinds. It includes pipeline registrations even where a specific shader variant optimizes out a binding. `SAMPLER` and `COMBINED_IMAGE_SAMPLER` identify samplers, `UNIFORM_BUFFER` identifies a block, `TEXEL_BUFFER` identifies a texel buffer, and `INPUT_ATTACHMENT` identifies a subpass input attachment. Older versions also contain individual uniform types, such as `VEC4` or the JSON literal `float`. `post_uniform_block_members` records names from post JSON in buffer order.
- `external_names.entry_points` and `external_names.attributes` identify engine entry and attribute names. `external_names.vertex` and `external_names.fragment` each contain `inputs`, `outputs`, `uniforms`, `samplers`, `uniform_blocks`, `interface_blocks`, and `candidate_includes`. Block entries have `storage`, `members` in source order and nullable `instance`.

The per-stage external name lists are conservative source-derived unions across conditional branches and reachable literal imports for that stage. They describe names worth preserving and can include inactive declarations. They carry no guarantee of active reflection, complete layout matching, or symbol coverage of custom source. Use the parsed stage declarations and the configured resource names together. Includes must be resolved under the actual stage, define set and backend conditions when building a compilation context.

`process-pack` reads a compact digest of these records and of the vanilla shader files instead. It is generated by `mcglsl export-metadata` into `crates/mcglsl/metadata/`. See [Pack metadata](../../docs/PACK_METADATA.md).
