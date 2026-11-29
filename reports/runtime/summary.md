# Minecraft runtime tests

A startup pass records pack selection, subsequent reload progress, and normal idle shutdown without a classified error.
A world pass records pack selection, reload progress, the in-world scene marker, and successful frame capture without a classified error.

| Version | Variant | Result | Applied | Shader entry files observed / packed | Includes observed / packed | New diagnostics | Log |
| --- | --- | --- | --- | ---: | ---: | ---: | --- |
| 1.21.1 | minified | startup_warnings | yes | 115 / 125 | 4 / 4 | 0 | [log](v1-21-1/minified/log.txt), [capture](v1-21-1/trace-minified/result.json) |
| 1.21.1 | minified-typed | startup_warnings | yes | 115 / 125 | 4 / 4 | 0 | [log](v1-21-1/minified-typed/log.txt), [capture](v1-21-1/trace-minified-typed/result.json) |
| 1.21.1 | obfuscated-aggressive | startup_warnings | yes | 115 / 125 | 4 / 4 | 0 | [log](v1-21-1/obfuscated-aggressive/log.txt), [capture](v1-21-1/trace-obfuscated-aggressive/result.json) |
| 1.21.1 | obfuscated-aggressive-typed | startup_warnings | yes | 115 / 125 | 4 / 4 | 0 | [log](v1-21-1/obfuscated-aggressive-typed/log.txt), [capture](v1-21-1/trace-obfuscated-aggressive-typed/result.json) |
| 1.21.1 | obfuscated-balanced | startup_warnings | yes | 115 / 125 | 4 / 4 | 0 | [log](v1-21-1/obfuscated-balanced/log.txt), [capture](v1-21-1/trace-obfuscated-balanced/result.json) |
| 1.21.1 | obfuscated-balanced-r3 | startup_warnings | yes | 115 / 125 | 4 / 4 | 0 | [log](v1-21-1/obfuscated-balanced-r3/log.txt), [capture](v1-21-1/trace-obfuscated-balanced-r3/result.json) |
| 1.21.1 | obfuscated-balanced-typed | startup_warnings | yes | 115 / 125 | 4 / 4 | 0 | [log](v1-21-1/obfuscated-balanced-typed/log.txt), [capture](v1-21-1/trace-obfuscated-balanced-typed/result.json) |
| 1.21.1 | obfuscated-conservative | startup_warnings | yes | 115 / 125 | 4 / 4 | 0 | [log](v1-21-1/obfuscated-conservative/log.txt), [capture](v1-21-1/trace-obfuscated-conservative/result.json) |
| 1.21.1 | original | startup_warnings | yes | 115 / 125 | 4 / 4 | — | [log](v1-21-1/original/log.txt), [capture](v1-21-1/trace/result.json), [probe](v1-21-1/probe-c6a7454478c0/result.json) |
| 1.21.1 | probe-c6a7454478c0 | client_errors (probe detected) | unconfirmed | — / 125 | — / 4 | — | [log](v1-21-1/probe-c6a7454478c0/log.txt) |
| 1.21.1 | trace | startup_warnings | yes | 115 / 125 | 4 / 4 | — | [log](v1-21-1/trace/log.txt) |
| 1.21.1 | trace-minified | startup_warnings | yes | 115 / 125 | 4 / 4 | 0 | [log](v1-21-1/trace-minified/log.txt) |
| 1.21.1 | trace-minified-typed | startup_warnings | yes | 115 / 125 | 4 / 4 | 0 | [log](v1-21-1/trace-minified-typed/log.txt) |
| 1.21.1 | trace-obfuscated-aggressive | startup_warnings | yes | 115 / 125 | 4 / 4 | 0 | [log](v1-21-1/trace-obfuscated-aggressive/log.txt) |
| 1.21.1 | trace-obfuscated-aggressive-typed | startup_warnings | yes | 115 / 125 | 4 / 4 | 0 | [log](v1-21-1/trace-obfuscated-aggressive-typed/log.txt) |
| 1.21.1 | trace-obfuscated-balanced | startup_warnings | yes | 115 / 125 | 4 / 4 | 0 | [log](v1-21-1/trace-obfuscated-balanced/log.txt) |
| 1.21.1 | trace-obfuscated-balanced-r3 | startup_warnings | yes | 115 / 125 | 4 / 4 | 0 | [log](v1-21-1/trace-obfuscated-balanced-r3/log.txt) |
| 1.21.1 | trace-obfuscated-balanced-typed | startup_warnings | yes | 115 / 125 | 4 / 4 | 0 | [log](v1-21-1/trace-obfuscated-balanced-typed/log.txt) |
| 1.21.1 | trace-obfuscated-conservative | startup_warnings | yes | 115 / 125 | 4 / 4 | 0 | [log](v1-21-1/trace-obfuscated-conservative/log.txt) |
| 1.21.1 | world-glowing-minified | world_warnings | yes | — / 125 | — / 4 | 0 | [log](v1-21-1/world-glowing-minified/log.txt) |
| 1.21.1 | world-glowing-minified-typed | world_warnings | yes | — / 125 | — / 4 | 0 | [log](v1-21-1/world-glowing-minified-typed/log.txt) |
| 1.21.1 | world-glowing-obfuscated-aggressive | world_warnings | yes | — / 125 | — / 4 | 0 | [log](v1-21-1/world-glowing-obfuscated-aggressive/log.txt) |
| 1.21.1 | world-glowing-obfuscated-aggressive-typed | world_warnings | yes | — / 125 | — / 4 | 0 | [log](v1-21-1/world-glowing-obfuscated-aggressive-typed/log.txt) |
| 1.21.1 | world-glowing-obfuscated-balanced | world_warnings | yes | — / 125 | — / 4 | 0 | [log](v1-21-1/world-glowing-obfuscated-balanced/log.txt) |
| 1.21.1 | world-glowing-obfuscated-balanced-r3 | world_warnings | yes | — / 125 | — / 4 | 0 | [log](v1-21-1/world-glowing-obfuscated-balanced-r3/log.txt) |
| 1.21.1 | world-glowing-obfuscated-balanced-typed | world_warnings | yes | — / 125 | — / 4 | 0 | [log](v1-21-1/world-glowing-obfuscated-balanced-typed/log.txt) |
| 1.21.1 | world-glowing-obfuscated-conservative | world_warnings | yes | — / 125 | — / 4 | 0 | [log](v1-21-1/world-glowing-obfuscated-conservative/log.txt) |
| 1.21.1 | world-glowing-original | world_warnings | yes | 117 / 125 | 4 / 4 | — | [log](v1-21-1/world-glowing-original/log.txt), [capture](v1-21-1/world-glowing-trace/result.json) |
| 1.21.1 | world-glowing-trace | world_warnings | yes | 117 / 125 | 4 / 4 | — | [log](v1-21-1/world-glowing-trace/log.txt) |
| 1.21.2 | minified | startup_pass | yes | 65 / 80 | 4 / 4 | 0 | [log](v1-21-2/minified/log.txt), [capture](v1-21-2/trace-minified/result.json) |
| 1.21.2 | minified-typed | startup_pass | yes | 65 / 80 | 4 / 4 | 0 | [log](v1-21-2/minified-typed/log.txt), [capture](v1-21-2/trace-minified-typed/result.json) |
| 1.21.2 | obfuscated-aggressive | startup_pass | yes | 65 / 80 | 4 / 4 | 0 | [log](v1-21-2/obfuscated-aggressive/log.txt), [capture](v1-21-2/trace-obfuscated-aggressive/result.json) |
| 1.21.2 | obfuscated-aggressive-typed | startup_pass | yes | 65 / 80 | 4 / 4 | 0 | [log](v1-21-2/obfuscated-aggressive-typed/log.txt), [capture](v1-21-2/trace-obfuscated-aggressive-typed/result.json) |
| 1.21.2 | obfuscated-balanced | startup_pass | yes | 65 / 80 | 4 / 4 | 0 | [log](v1-21-2/obfuscated-balanced/log.txt), [capture](v1-21-2/trace-obfuscated-balanced/result.json) |
| 1.21.2 | obfuscated-balanced-typed | startup_pass | yes | 65 / 80 | 4 / 4 | 0 | [log](v1-21-2/obfuscated-balanced-typed/log.txt), [capture](v1-21-2/trace-obfuscated-balanced-typed/result.json) |
| 1.21.2 | obfuscated-conservative | startup_pass | yes | 65 / 80 | 4 / 4 | 0 | [log](v1-21-2/obfuscated-conservative/log.txt), [capture](v1-21-2/trace-obfuscated-conservative/result.json) |
| 1.21.2 | original | startup_pass | yes | 65 / 80 | 4 / 4 | — | [log](v1-21-2/original/log.txt), [capture](v1-21-2/trace/result.json) |
| 1.21.2 | trace | startup_pass | yes | 65 / 80 | 4 / 4 | — | [log](v1-21-2/trace/log.txt) |
| 1.21.2 | trace-minified | startup_pass | yes | 65 / 80 | 4 / 4 | 0 | [log](v1-21-2/trace-minified/log.txt) |
| 1.21.2 | trace-minified-typed | startup_pass | yes | 65 / 80 | 4 / 4 | 0 | [log](v1-21-2/trace-minified-typed/log.txt) |
| 1.21.2 | trace-obfuscated-aggressive | startup_pass | yes | 65 / 80 | 4 / 4 | 0 | [log](v1-21-2/trace-obfuscated-aggressive/log.txt) |
| 1.21.2 | trace-obfuscated-aggressive-typed | startup_pass | yes | 65 / 80 | 4 / 4 | 0 | [log](v1-21-2/trace-obfuscated-aggressive-typed/log.txt) |
| 1.21.2 | trace-obfuscated-balanced | startup_pass | yes | 65 / 80 | 4 / 4 | 0 | [log](v1-21-2/trace-obfuscated-balanced/log.txt) |
| 1.21.2 | trace-obfuscated-balanced-typed | startup_pass | yes | 65 / 80 | 4 / 4 | 0 | [log](v1-21-2/trace-obfuscated-balanced-typed/log.txt) |
| 1.21.2 | trace-obfuscated-conservative | startup_pass | yes | 65 / 80 | 4 / 4 | 0 | [log](v1-21-2/trace-obfuscated-conservative/log.txt) |
| 1.21.2 | world-glowing-minified | world_pass | yes | — / 80 | — / 4 | 0 | [log](v1-21-2/world-glowing-minified/log.txt) |
| 1.21.2 | world-glowing-minified-typed | world_pass | yes | — / 80 | — / 4 | 0 | [log](v1-21-2/world-glowing-minified-typed/log.txt) |
| 1.21.2 | world-glowing-obfuscated-aggressive | world_pass | yes | — / 80 | — / 4 | 0 | [log](v1-21-2/world-glowing-obfuscated-aggressive/log.txt) |
| 1.21.2 | world-glowing-obfuscated-aggressive-typed | world_pass | yes | — / 80 | — / 4 | 0 | [log](v1-21-2/world-glowing-obfuscated-aggressive-typed/log.txt) |
| 1.21.2 | world-glowing-obfuscated-balanced | world_pass | yes | — / 80 | — / 4 | 0 | [log](v1-21-2/world-glowing-obfuscated-balanced/log.txt) |
| 1.21.2 | world-glowing-obfuscated-balanced-typed | world_pass | yes | — / 80 | — / 4 | 0 | [log](v1-21-2/world-glowing-obfuscated-balanced-typed/log.txt) |
| 1.21.2 | world-glowing-obfuscated-conservative | world_pass | yes | — / 80 | — / 4 | 0 | [log](v1-21-2/world-glowing-obfuscated-conservative/log.txt) |
| 1.21.2 | world-glowing-original | world_pass | yes | 74 / 80 | 4 / 4 | — | [log](v1-21-2/world-glowing-original/log.txt), [capture](v1-21-2/world-glowing-trace/result.json) |
| 1.21.2 | world-glowing-trace | world_pass | yes | 74 / 80 | 4 / 4 | — | [log](v1-21-2/world-glowing-trace/log.txt) |
| 1.21.4 | minified | startup_pass | yes | 79 / 80 | 4 / 4 | 0 | [log](v1-21-4/minified/log.txt), [capture](v1-21-4/trace-minified/result.json) |
| 1.21.4 | minified-typed | startup_pass | yes | 79 / 80 | 4 / 4 | 0 | [log](v1-21-4/minified-typed/log.txt), [capture](v1-21-4/trace-minified-typed/result.json) |
| 1.21.4 | obfuscated-aggressive | startup_pass | yes | 79 / 80 | 4 / 4 | 0 | [log](v1-21-4/obfuscated-aggressive/log.txt), [capture](v1-21-4/trace-obfuscated-aggressive/result.json) |
| 1.21.4 | obfuscated-aggressive-typed | startup_pass | yes | 79 / 80 | 4 / 4 | 0 | [log](v1-21-4/obfuscated-aggressive-typed/log.txt), [capture](v1-21-4/trace-obfuscated-aggressive-typed/result.json) |
| 1.21.4 | obfuscated-balanced | startup_pass | yes | 79 / 80 | 4 / 4 | 0 | [log](v1-21-4/obfuscated-balanced/log.txt), [capture](v1-21-4/trace-obfuscated-balanced/result.json) |
| 1.21.4 | obfuscated-balanced-typed | startup_pass | yes | 79 / 80 | 4 / 4 | 0 | [log](v1-21-4/obfuscated-balanced-typed/log.txt), [capture](v1-21-4/trace-obfuscated-balanced-typed/result.json) |
| 1.21.4 | obfuscated-conservative | startup_pass | yes | 79 / 80 | 4 / 4 | 0 | [log](v1-21-4/obfuscated-conservative/log.txt), [capture](v1-21-4/trace-obfuscated-conservative/result.json) |
| 1.21.4 | original | startup_pass | yes | 79 / 80 | 4 / 4 | — | [log](v1-21-4/original/log.txt), [capture](v1-21-4/trace/result.json) |
| 1.21.4 | trace | startup_pass | yes | 79 / 80 | 4 / 4 | — | [log](v1-21-4/trace/log.txt) |
| 1.21.4 | trace-minified | startup_pass | yes | 79 / 80 | 4 / 4 | 0 | [log](v1-21-4/trace-minified/log.txt) |
| 1.21.4 | trace-minified-typed | startup_pass | yes | 79 / 80 | 4 / 4 | 0 | [log](v1-21-4/trace-minified-typed/log.txt) |
| 1.21.4 | trace-obfuscated-aggressive | startup_pass | yes | 79 / 80 | 4 / 4 | 0 | [log](v1-21-4/trace-obfuscated-aggressive/log.txt) |
| 1.21.4 | trace-obfuscated-aggressive-typed | startup_pass | yes | 79 / 80 | 4 / 4 | 0 | [log](v1-21-4/trace-obfuscated-aggressive-typed/log.txt) |
| 1.21.4 | trace-obfuscated-balanced | startup_pass | yes | 79 / 80 | 4 / 4 | 0 | [log](v1-21-4/trace-obfuscated-balanced/log.txt) |
| 1.21.4 | trace-obfuscated-balanced-typed | startup_pass | yes | 79 / 80 | 4 / 4 | 0 | [log](v1-21-4/trace-obfuscated-balanced-typed/log.txt) |
| 1.21.4 | trace-obfuscated-conservative | startup_pass | yes | 79 / 80 | 4 / 4 | 0 | [log](v1-21-4/trace-obfuscated-conservative/log.txt) |
| 1.21.4 | world-glowing-minified | world_pass | yes | — / 80 | — / 4 | 0 | [log](v1-21-4/world-glowing-minified/log.txt) |
| 1.21.4 | world-glowing-minified-typed | world_pass | yes | — / 80 | — / 4 | 0 | [log](v1-21-4/world-glowing-minified-typed/log.txt) |
| 1.21.4 | world-glowing-obfuscated-aggressive | world_pass | yes | — / 80 | — / 4 | 0 | [log](v1-21-4/world-glowing-obfuscated-aggressive/log.txt) |
| 1.21.4 | world-glowing-obfuscated-aggressive-typed | world_pass | yes | — / 80 | — / 4 | 0 | [log](v1-21-4/world-glowing-obfuscated-aggressive-typed/log.txt) |
| 1.21.4 | world-glowing-obfuscated-balanced | world_pass | yes | — / 80 | — / 4 | 0 | [log](v1-21-4/world-glowing-obfuscated-balanced/log.txt) |
| 1.21.4 | world-glowing-obfuscated-balanced-typed | world_pass | yes | — / 80 | — / 4 | 0 | [log](v1-21-4/world-glowing-obfuscated-balanced-typed/log.txt) |
| 1.21.4 | world-glowing-obfuscated-conservative | world_pass | yes | — / 80 | — / 4 | 0 | [log](v1-21-4/world-glowing-obfuscated-conservative/log.txt) |
| 1.21.4 | world-glowing-original | world_pass | yes | 79 / 80 | 4 / 4 | — | [log](v1-21-4/world-glowing-original/log.txt), [capture](v1-21-4/world-glowing-trace/result.json) |
| 1.21.4 | world-glowing-trace | world_pass | yes | 79 / 80 | 4 / 4 | — | [log](v1-21-4/world-glowing-trace/log.txt) |
| 1.21.4 | world-minified | world_pass | yes | 79 / 80 | 4 / 4 | 0 | [log](v1-21-4/world-minified/log.txt), [capture](v1-21-4/world-trace-minified/result.json) |
| 1.21.4 | world-original | world_pass | yes | 79 / 80 | 4 / 4 | — | [log](v1-21-4/world-original/log.txt), [capture](v1-21-4/world-trace/result.json) |
| 1.21.4 | world-trace | world_pass | yes | 79 / 80 | 4 / 4 | — | [log](v1-21-4/world-trace/log.txt) |
| 1.21.4 | world-trace-minified | world_pass | yes | 79 / 80 | 4 / 4 | 0 | [log](v1-21-4/world-trace-minified/log.txt) |
| 1.21.5 | minified | startup_pass | yes | 63 / 82 | 4 / 4 | 0 | [log](v1-21-5/minified/log.txt), [capture](v1-21-5/trace-minified/result.json) |
| 1.21.5 | minified-typed | startup_pass | yes | 63 / 82 | 4 / 4 | 0 | [log](v1-21-5/minified-typed/log.txt), [capture](v1-21-5/trace-minified-typed/result.json) |
| 1.21.5 | obfuscated-aggressive | startup_pass | yes | 63 / 82 | 4 / 4 | 0 | [log](v1-21-5/obfuscated-aggressive/log.txt), [capture](v1-21-5/trace-obfuscated-aggressive/result.json) |
| 1.21.5 | obfuscated-aggressive-typed | startup_pass | yes | 63 / 82 | 4 / 4 | 0 | [log](v1-21-5/obfuscated-aggressive-typed/log.txt), [capture](v1-21-5/trace-obfuscated-aggressive-typed/result.json) |
| 1.21.5 | obfuscated-balanced | startup_pass | yes | 63 / 82 | 4 / 4 | 0 | [log](v1-21-5/obfuscated-balanced/log.txt), [capture](v1-21-5/trace-obfuscated-balanced/result.json) |
| 1.21.5 | obfuscated-balanced-typed | startup_pass | yes | 63 / 82 | 4 / 4 | 0 | [log](v1-21-5/obfuscated-balanced-typed/log.txt), [capture](v1-21-5/trace-obfuscated-balanced-typed/result.json) |
| 1.21.5 | obfuscated-conservative | startup_pass | yes | 63 / 82 | 4 / 4 | 0 | [log](v1-21-5/obfuscated-conservative/log.txt), [capture](v1-21-5/trace-obfuscated-conservative/result.json) |
| 1.21.5 | original | startup_pass | yes | 63 / 82 | 4 / 4 | — | [log](v1-21-5/original/log.txt), [capture](v1-21-5/trace/result.json) |
| 1.21.5 | trace | startup_pass | yes | 63 / 82 | 4 / 4 | — | [log](v1-21-5/trace/log.txt) |
| 1.21.5 | trace-minified | startup_pass | yes | 63 / 82 | 4 / 4 | 0 | [log](v1-21-5/trace-minified/log.txt) |
| 1.21.5 | trace-minified-typed | startup_pass | yes | 63 / 82 | 4 / 4 | 0 | [log](v1-21-5/trace-minified-typed/log.txt) |
| 1.21.5 | trace-obfuscated-aggressive | startup_pass | yes | 63 / 82 | 4 / 4 | 0 | [log](v1-21-5/trace-obfuscated-aggressive/log.txt) |
| 1.21.5 | trace-obfuscated-aggressive-typed | startup_pass | yes | 63 / 82 | 4 / 4 | 0 | [log](v1-21-5/trace-obfuscated-aggressive-typed/log.txt) |
| 1.21.5 | trace-obfuscated-balanced | startup_pass | yes | 63 / 82 | 4 / 4 | 0 | [log](v1-21-5/trace-obfuscated-balanced/log.txt) |
| 1.21.5 | trace-obfuscated-balanced-typed | startup_pass | yes | 63 / 82 | 4 / 4 | 0 | [log](v1-21-5/trace-obfuscated-balanced-typed/log.txt) |
| 1.21.5 | trace-obfuscated-conservative | startup_pass | yes | 63 / 82 | 4 / 4 | 0 | [log](v1-21-5/trace-obfuscated-conservative/log.txt) |
| 1.21.5 | world-glowing-minified | world_pass | yes | — / 82 | — / 4 | 0 | [log](v1-21-5/world-glowing-minified/log.txt) |
| 1.21.5 | world-glowing-minified-typed | world_pass | yes | — / 82 | — / 4 | 0 | [log](v1-21-5/world-glowing-minified-typed/log.txt) |
| 1.21.5 | world-glowing-obfuscated-aggressive | world_pass | yes | — / 82 | — / 4 | 0 | [log](v1-21-5/world-glowing-obfuscated-aggressive/log.txt) |
| 1.21.5 | world-glowing-obfuscated-aggressive-typed | world_pass | yes | — / 82 | — / 4 | 0 | [log](v1-21-5/world-glowing-obfuscated-aggressive-typed/log.txt) |
| 1.21.5 | world-glowing-obfuscated-balanced | world_pass | yes | — / 82 | — / 4 | 0 | [log](v1-21-5/world-glowing-obfuscated-balanced/log.txt) |
| 1.21.5 | world-glowing-obfuscated-balanced-typed | world_pass | yes | — / 82 | — / 4 | 0 | [log](v1-21-5/world-glowing-obfuscated-balanced-typed/log.txt) |
| 1.21.5 | world-glowing-obfuscated-conservative | world_pass | yes | — / 82 | — / 4 | 0 | [log](v1-21-5/world-glowing-obfuscated-conservative/log.txt) |
| 1.21.5 | world-glowing-original | world_pass | yes | 72 / 82 | 4 / 4 | — | [log](v1-21-5/world-glowing-original/log.txt), [capture](v1-21-5/world-glowing-trace/result.json) |
| 1.21.5 | world-glowing-trace | world_pass | yes | 72 / 82 | 4 / 4 | — | [log](v1-21-5/world-glowing-trace/log.txt) |
| 1.21.5 | world-minified | world_pass | yes | 72 / 82 | 4 / 4 | 0 | [log](v1-21-5/world-minified/log.txt), [capture](v1-21-5/world-trace-minified/result.json) |
| 1.21.5 | world-original | world_pass | yes | 72 / 82 | 4 / 4 | — | [log](v1-21-5/world-original/log.txt), [capture](v1-21-5/world-trace/result.json) |
| 1.21.5 | world-trace | world_pass | yes | 72 / 82 | 4 / 4 | — | [log](v1-21-5/world-trace/log.txt) |
| 1.21.5 | world-trace-minified | world_pass | yes | 72 / 82 | 4 / 4 | 0 | [log](v1-21-5/world-trace-minified/log.txt) |
| 1.21.6 | minified | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-6/minified/log.txt), [capture](v1-21-6/trace-minified/result.json) |
| 1.21.6 | minified-typed | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-6/minified-typed/log.txt), [capture](v1-21-6/trace-minified-typed/result.json) |
| 1.21.6 | obfuscated-aggressive | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-6/obfuscated-aggressive/log.txt), [capture](v1-21-6/trace-obfuscated-aggressive/result.json) |
| 1.21.6 | obfuscated-aggressive-r3 | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-6/obfuscated-aggressive-r3/log.txt), [capture](v1-21-6/trace-obfuscated-aggressive-r3/result.json) |
| 1.21.6 | obfuscated-aggressive-typed | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-6/obfuscated-aggressive-typed/log.txt), [capture](v1-21-6/trace-obfuscated-aggressive-typed/result.json) |
| 1.21.6 | obfuscated-balanced | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-6/obfuscated-balanced/log.txt), [capture](v1-21-6/trace-obfuscated-balanced/result.json) |
| 1.21.6 | obfuscated-balanced-r3 | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-6/obfuscated-balanced-r3/log.txt), [capture](v1-21-6/trace-obfuscated-balanced-r3/result.json) |
| 1.21.6 | obfuscated-balanced-typed | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-6/obfuscated-balanced-typed/log.txt), [capture](v1-21-6/trace-obfuscated-balanced-typed/result.json) |
| 1.21.6 | obfuscated-conservative | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-6/obfuscated-conservative/log.txt), [capture](v1-21-6/trace-obfuscated-conservative/result.json) |
| 1.21.6 | original | startup_pass | yes | 67 / 88 | 6 / 6 | — | [log](v1-21-6/original/log.txt), [capture](v1-21-6/trace/result.json) |
| 1.21.6 | trace | startup_pass | yes | 67 / 88 | 6 / 6 | — | [log](v1-21-6/trace/log.txt) |
| 1.21.6 | trace-minified | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-6/trace-minified/log.txt) |
| 1.21.6 | trace-minified-typed | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-6/trace-minified-typed/log.txt) |
| 1.21.6 | trace-obfuscated-aggressive | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-6/trace-obfuscated-aggressive/log.txt) |
| 1.21.6 | trace-obfuscated-aggressive-r3 | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-6/trace-obfuscated-aggressive-r3/log.txt) |
| 1.21.6 | trace-obfuscated-aggressive-typed | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-6/trace-obfuscated-aggressive-typed/log.txt) |
| 1.21.6 | trace-obfuscated-balanced | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-6/trace-obfuscated-balanced/log.txt) |
| 1.21.6 | trace-obfuscated-balanced-r3 | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-6/trace-obfuscated-balanced-r3/log.txt) |
| 1.21.6 | trace-obfuscated-balanced-typed | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-6/trace-obfuscated-balanced-typed/log.txt) |
| 1.21.6 | trace-obfuscated-conservative | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-6/trace-obfuscated-conservative/log.txt) |
| 1.21.6 | world-glowing-minified | world_pass | yes | — / 88 | — / 6 | 0 | [log](v1-21-6/world-glowing-minified/log.txt) |
| 1.21.6 | world-glowing-minified-typed | world_pass | yes | — / 88 | — / 6 | 0 | [log](v1-21-6/world-glowing-minified-typed/log.txt) |
| 1.21.6 | world-glowing-obfuscated-aggressive | world_pass | yes | — / 88 | — / 6 | 0 | [log](v1-21-6/world-glowing-obfuscated-aggressive/log.txt) |
| 1.21.6 | world-glowing-obfuscated-aggressive-r3 | world_pass | yes | — / 88 | — / 6 | 0 | [log](v1-21-6/world-glowing-obfuscated-aggressive-r3/log.txt) |
| 1.21.6 | world-glowing-obfuscated-aggressive-typed | world_pass | yes | — / 88 | — / 6 | 0 | [log](v1-21-6/world-glowing-obfuscated-aggressive-typed/log.txt) |
| 1.21.6 | world-glowing-obfuscated-balanced | world_pass | yes | — / 88 | — / 6 | 0 | [log](v1-21-6/world-glowing-obfuscated-balanced/log.txt) |
| 1.21.6 | world-glowing-obfuscated-balanced-r3 | world_pass | yes | — / 88 | — / 6 | 0 | [log](v1-21-6/world-glowing-obfuscated-balanced-r3/log.txt) |
| 1.21.6 | world-glowing-obfuscated-balanced-typed | world_pass | yes | — / 88 | — / 6 | 0 | [log](v1-21-6/world-glowing-obfuscated-balanced-typed/log.txt) |
| 1.21.6 | world-glowing-obfuscated-conservative | world_pass | yes | — / 88 | — / 6 | 0 | [log](v1-21-6/world-glowing-obfuscated-conservative/log.txt) |
| 1.21.6 | world-glowing-original | world_pass | yes | 76 / 88 | 6 / 6 | — | [log](v1-21-6/world-glowing-original/log.txt), [capture](v1-21-6/world-glowing-trace/result.json) |
| 1.21.6 | world-glowing-trace | world_pass | yes | 76 / 88 | 6 / 6 | — | [log](v1-21-6/world-glowing-trace/log.txt) |
| 1.21.7 | minified | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-7/minified/log.txt), [capture](v1-21-7/trace-minified/result.json) |
| 1.21.7 | minified-typed | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-7/minified-typed/log.txt), [capture](v1-21-7/trace-minified-typed/result.json) |
| 1.21.7 | obfuscated-aggressive | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-7/obfuscated-aggressive/log.txt), [capture](v1-21-7/trace-obfuscated-aggressive/result.json) |
| 1.21.7 | obfuscated-aggressive-r3 | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-7/obfuscated-aggressive-r3/log.txt), [capture](v1-21-7/trace-obfuscated-aggressive-r3/result.json) |
| 1.21.7 | obfuscated-aggressive-typed | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-7/obfuscated-aggressive-typed/log.txt), [capture](v1-21-7/trace-obfuscated-aggressive-typed/result.json) |
| 1.21.7 | obfuscated-balanced | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-7/obfuscated-balanced/log.txt), [capture](v1-21-7/trace-obfuscated-balanced/result.json) |
| 1.21.7 | obfuscated-balanced-r3 | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-7/obfuscated-balanced-r3/log.txt), [capture](v1-21-7/trace-obfuscated-balanced-r3/result.json) |
| 1.21.7 | obfuscated-balanced-typed | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-7/obfuscated-balanced-typed/log.txt), [capture](v1-21-7/trace-obfuscated-balanced-typed/result.json) |
| 1.21.7 | obfuscated-conservative | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-7/obfuscated-conservative/log.txt), [capture](v1-21-7/trace-obfuscated-conservative/result.json) |
| 1.21.7 | original | startup_pass | yes | 67 / 88 | 6 / 6 | — | [log](v1-21-7/original/log.txt), [capture](v1-21-7/trace/result.json) |
| 1.21.7 | trace | startup_pass | yes | 67 / 88 | 6 / 6 | — | [log](v1-21-7/trace/log.txt) |
| 1.21.7 | trace-minified | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-7/trace-minified/log.txt) |
| 1.21.7 | trace-minified-typed | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-7/trace-minified-typed/log.txt) |
| 1.21.7 | trace-obfuscated-aggressive | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-7/trace-obfuscated-aggressive/log.txt) |
| 1.21.7 | trace-obfuscated-aggressive-r3 | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-7/trace-obfuscated-aggressive-r3/log.txt) |
| 1.21.7 | trace-obfuscated-aggressive-typed | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-7/trace-obfuscated-aggressive-typed/log.txt) |
| 1.21.7 | trace-obfuscated-balanced | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-7/trace-obfuscated-balanced/log.txt) |
| 1.21.7 | trace-obfuscated-balanced-r3 | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-7/trace-obfuscated-balanced-r3/log.txt) |
| 1.21.7 | trace-obfuscated-balanced-typed | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-7/trace-obfuscated-balanced-typed/log.txt) |
| 1.21.7 | trace-obfuscated-conservative | startup_pass | yes | 67 / 88 | 6 / 6 | 0 | [log](v1-21-7/trace-obfuscated-conservative/log.txt) |
| 1.21.7 | world-glowing-minified | world_pass | yes | — / 88 | — / 6 | 0 | [log](v1-21-7/world-glowing-minified/log.txt) |
| 1.21.7 | world-glowing-minified-typed | world_pass | yes | — / 88 | — / 6 | 0 | [log](v1-21-7/world-glowing-minified-typed/log.txt) |
| 1.21.7 | world-glowing-obfuscated-aggressive | world_pass | yes | — / 88 | — / 6 | 0 | [log](v1-21-7/world-glowing-obfuscated-aggressive/log.txt) |
| 1.21.7 | world-glowing-obfuscated-aggressive-r3 | world_pass | yes | — / 88 | — / 6 | 0 | [log](v1-21-7/world-glowing-obfuscated-aggressive-r3/log.txt) |
| 1.21.7 | world-glowing-obfuscated-aggressive-typed | world_pass | yes | — / 88 | — / 6 | 0 | [log](v1-21-7/world-glowing-obfuscated-aggressive-typed/log.txt) |
| 1.21.7 | world-glowing-obfuscated-balanced | world_pass | yes | — / 88 | — / 6 | 0 | [log](v1-21-7/world-glowing-obfuscated-balanced/log.txt) |
| 1.21.7 | world-glowing-obfuscated-balanced-r3 | world_pass | yes | — / 88 | — / 6 | 0 | [log](v1-21-7/world-glowing-obfuscated-balanced-r3/log.txt) |
| 1.21.7 | world-glowing-obfuscated-balanced-typed | world_pass | yes | — / 88 | — / 6 | 0 | [log](v1-21-7/world-glowing-obfuscated-balanced-typed/log.txt) |
| 1.21.7 | world-glowing-obfuscated-conservative | world_pass | yes | — / 88 | — / 6 | 0 | [log](v1-21-7/world-glowing-obfuscated-conservative/log.txt) |
| 1.21.7 | world-glowing-original | world_pass | yes | 76 / 88 | 6 / 6 | — | [log](v1-21-7/world-glowing-original/log.txt), [capture](v1-21-7/world-glowing-trace/result.json) |
| 1.21.7 | world-glowing-trace | world_pass | yes | 76 / 88 | 6 / 6 | — | [log](v1-21-7/world-glowing-trace/log.txt) |
| 1.21.9 | minified | startup_pass | yes | 69 / 79 | 6 / 6 | 0 | [log](v1-21-9/minified/log.txt), [capture](v1-21-9/trace-minified/result.json) |
| 1.21.9 | minified-typed | startup_pass | yes | 69 / 79 | 6 / 6 | 0 | [log](v1-21-9/minified-typed/log.txt), [capture](v1-21-9/trace-minified-typed/result.json) |
| 1.21.9 | obfuscated-aggressive | startup_pass | yes | 69 / 79 | 6 / 6 | 0 | [log](v1-21-9/obfuscated-aggressive/log.txt), [capture](v1-21-9/trace-obfuscated-aggressive/result.json) |
| 1.21.9 | obfuscated-aggressive-r3 | startup_pass | yes | 69 / 79 | 6 / 6 | 0 | [log](v1-21-9/obfuscated-aggressive-r3/log.txt), [capture](v1-21-9/trace-obfuscated-aggressive-r3/result.json) |
| 1.21.9 | obfuscated-aggressive-typed | startup_pass | yes | 69 / 79 | 6 / 6 | 0 | [log](v1-21-9/obfuscated-aggressive-typed/log.txt), [capture](v1-21-9/trace-obfuscated-aggressive-typed/result.json) |
| 1.21.9 | obfuscated-balanced | startup_pass | yes | 69 / 79 | 6 / 6 | 0 | [log](v1-21-9/obfuscated-balanced/log.txt), [capture](v1-21-9/trace-obfuscated-balanced/result.json) |
| 1.21.9 | obfuscated-balanced-r3 | startup_pass | yes | 69 / 79 | 6 / 6 | 0 | [log](v1-21-9/obfuscated-balanced-r3/log.txt), [capture](v1-21-9/trace-obfuscated-balanced-r3/result.json) |
| 1.21.9 | obfuscated-balanced-typed | startup_pass | yes | 69 / 79 | 6 / 6 | 0 | [log](v1-21-9/obfuscated-balanced-typed/log.txt), [capture](v1-21-9/trace-obfuscated-balanced-typed/result.json) |
| 1.21.9 | obfuscated-conservative | startup_pass | yes | 69 / 79 | 6 / 6 | 0 | [log](v1-21-9/obfuscated-conservative/log.txt), [capture](v1-21-9/trace-obfuscated-conservative/result.json) |
| 1.21.9 | original | startup_pass | yes | 69 / 79 | 6 / 6 | — | [log](v1-21-9/original/log.txt), [capture](v1-21-9/trace/result.json) |
| 1.21.9 | trace | startup_pass | yes | 69 / 79 | 6 / 6 | — | [log](v1-21-9/trace/log.txt) |
| 1.21.9 | trace-minified | startup_pass | yes | 69 / 79 | 6 / 6 | 0 | [log](v1-21-9/trace-minified/log.txt) |
| 1.21.9 | trace-minified-typed | startup_pass | yes | 69 / 79 | 6 / 6 | 0 | [log](v1-21-9/trace-minified-typed/log.txt) |
| 1.21.9 | trace-obfuscated-aggressive | startup_pass | yes | 69 / 79 | 6 / 6 | 0 | [log](v1-21-9/trace-obfuscated-aggressive/log.txt) |
| 1.21.9 | trace-obfuscated-aggressive-r3 | startup_pass | yes | 69 / 79 | 6 / 6 | 0 | [log](v1-21-9/trace-obfuscated-aggressive-r3/log.txt) |
| 1.21.9 | trace-obfuscated-aggressive-typed | startup_pass | yes | 69 / 79 | 6 / 6 | 0 | [log](v1-21-9/trace-obfuscated-aggressive-typed/log.txt) |
| 1.21.9 | trace-obfuscated-balanced | startup_pass | yes | 69 / 79 | 6 / 6 | 0 | [log](v1-21-9/trace-obfuscated-balanced/log.txt) |
| 1.21.9 | trace-obfuscated-balanced-r3 | startup_pass | yes | 69 / 79 | 6 / 6 | 0 | [log](v1-21-9/trace-obfuscated-balanced-r3/log.txt) |
| 1.21.9 | trace-obfuscated-balanced-typed | startup_pass | yes | 69 / 79 | 6 / 6 | 0 | [log](v1-21-9/trace-obfuscated-balanced-typed/log.txt) |
| 1.21.9 | trace-obfuscated-conservative | startup_pass | yes | 69 / 79 | 6 / 6 | 0 | [log](v1-21-9/trace-obfuscated-conservative/log.txt) |
| 1.21.9 | world-glowing-minified | world_pass | yes | — / 79 | — / 6 | 0 | [log](v1-21-9/world-glowing-minified/log.txt) |
| 1.21.9 | world-glowing-minified-typed | world_pass | yes | — / 79 | — / 6 | 0 | [log](v1-21-9/world-glowing-minified-typed/log.txt) |
| 1.21.9 | world-glowing-obfuscated-aggressive | world_pass | yes | — / 79 | — / 6 | 0 | [log](v1-21-9/world-glowing-obfuscated-aggressive/log.txt) |
| 1.21.9 | world-glowing-obfuscated-aggressive-r3 | world_pass | yes | — / 79 | — / 6 | 0 | [log](v1-21-9/world-glowing-obfuscated-aggressive-r3/log.txt) |
| 1.21.9 | world-glowing-obfuscated-aggressive-typed | world_pass | yes | — / 79 | — / 6 | 0 | [log](v1-21-9/world-glowing-obfuscated-aggressive-typed/log.txt) |
| 1.21.9 | world-glowing-obfuscated-balanced | world_pass | yes | — / 79 | — / 6 | 0 | [log](v1-21-9/world-glowing-obfuscated-balanced/log.txt) |
| 1.21.9 | world-glowing-obfuscated-balanced-r3 | world_pass | yes | — / 79 | — / 6 | 0 | [log](v1-21-9/world-glowing-obfuscated-balanced-r3/log.txt) |
| 1.21.9 | world-glowing-obfuscated-balanced-typed | world_pass | yes | — / 79 | — / 6 | 0 | [log](v1-21-9/world-glowing-obfuscated-balanced-typed/log.txt) |
| 1.21.9 | world-glowing-obfuscated-conservative | world_pass | yes | — / 79 | — / 6 | 0 | [log](v1-21-9/world-glowing-obfuscated-conservative/log.txt) |
| 1.21.9 | world-glowing-original | world_pass | yes | 74 / 79 | 6 / 6 | — | [log](v1-21-9/world-glowing-original/log.txt), [capture](v1-21-9/world-glowing-trace/result.json) |
| 1.21.9 | world-glowing-trace | world_pass | yes | 74 / 79 | 6 / 6 | — | [log](v1-21-9/world-glowing-trace/log.txt) |
| 1.21.11 | minified | startup_pass | yes | 75 / 85 | 8 / 8 | 0 | [log](v1-21-11/minified/log.txt), [capture](v1-21-11/trace-minified/result.json) |
| 1.21.11 | minified-typed | startup_pass | yes | 75 / 85 | 8 / 8 | 0 | [log](v1-21-11/minified-typed/log.txt), [capture](v1-21-11/trace-minified-typed/result.json) |
| 1.21.11 | obfuscated-aggressive | startup_pass | yes | 75 / 85 | 8 / 8 | 0 | [log](v1-21-11/obfuscated-aggressive/log.txt), [capture](v1-21-11/trace-obfuscated-aggressive/result.json) |
| 1.21.11 | obfuscated-aggressive-r3 | startup_pass | yes | 75 / 85 | 8 / 8 | 0 | [log](v1-21-11/obfuscated-aggressive-r3/log.txt), [capture](v1-21-11/trace-obfuscated-aggressive-r3/result.json) |
| 1.21.11 | obfuscated-aggressive-typed | startup_pass | yes | 75 / 85 | 8 / 8 | 0 | [log](v1-21-11/obfuscated-aggressive-typed/log.txt), [capture](v1-21-11/trace-obfuscated-aggressive-typed/result.json) |
| 1.21.11 | obfuscated-balanced | startup_pass | yes | 75 / 85 | 8 / 8 | 0 | [log](v1-21-11/obfuscated-balanced/log.txt), [capture](v1-21-11/trace-obfuscated-balanced/result.json) |
| 1.21.11 | obfuscated-balanced-r3 | startup_pass | yes | 75 / 85 | 8 / 8 | 0 | [log](v1-21-11/obfuscated-balanced-r3/log.txt), [capture](v1-21-11/trace-obfuscated-balanced-r3/result.json) |
| 1.21.11 | obfuscated-balanced-typed | startup_pass | yes | 75 / 85 | 8 / 8 | 0 | [log](v1-21-11/obfuscated-balanced-typed/log.txt), [capture](v1-21-11/trace-obfuscated-balanced-typed/result.json) |
| 1.21.11 | obfuscated-conservative | startup_pass | yes | 75 / 85 | 8 / 8 | 0 | [log](v1-21-11/obfuscated-conservative/log.txt), [capture](v1-21-11/trace-obfuscated-conservative/result.json) |
| 1.21.11 | original | startup_pass | yes | 75 / 85 | 8 / 8 | — | [log](v1-21-11/original/log.txt), [capture](v1-21-11/trace/result.json) |
| 1.21.11 | trace | startup_pass | yes | 75 / 85 | 8 / 8 | — | [log](v1-21-11/trace/log.txt) |
| 1.21.11 | trace-minified | startup_pass | yes | 75 / 85 | 8 / 8 | 0 | [log](v1-21-11/trace-minified/log.txt) |
| 1.21.11 | trace-minified-typed | startup_pass | yes | 75 / 85 | 8 / 8 | 0 | [log](v1-21-11/trace-minified-typed/log.txt) |
| 1.21.11 | trace-obfuscated-aggressive | startup_pass | yes | 75 / 85 | 8 / 8 | 0 | [log](v1-21-11/trace-obfuscated-aggressive/log.txt) |
| 1.21.11 | trace-obfuscated-aggressive-r3 | startup_pass | yes | 75 / 85 | 8 / 8 | 0 | [log](v1-21-11/trace-obfuscated-aggressive-r3/log.txt) |
| 1.21.11 | trace-obfuscated-aggressive-typed | startup_pass | yes | 75 / 85 | 8 / 8 | 0 | [log](v1-21-11/trace-obfuscated-aggressive-typed/log.txt) |
| 1.21.11 | trace-obfuscated-balanced | startup_pass | yes | 75 / 85 | 8 / 8 | 0 | [log](v1-21-11/trace-obfuscated-balanced/log.txt) |
| 1.21.11 | trace-obfuscated-balanced-r3 | startup_pass | yes | 75 / 85 | 8 / 8 | 0 | [log](v1-21-11/trace-obfuscated-balanced-r3/log.txt) |
| 1.21.11 | trace-obfuscated-balanced-typed | startup_pass | yes | 75 / 85 | 8 / 8 | 0 | [log](v1-21-11/trace-obfuscated-balanced-typed/log.txt) |
| 1.21.11 | trace-obfuscated-conservative | startup_pass | yes | 75 / 85 | 8 / 8 | 0 | [log](v1-21-11/trace-obfuscated-conservative/log.txt) |
| 1.21.11 | world-glowing-minified | world_pass | yes | — / 85 | — / 8 | 0 | [log](v1-21-11/world-glowing-minified/log.txt) |
| 1.21.11 | world-glowing-minified-typed | world_pass | yes | — / 85 | — / 8 | 0 | [log](v1-21-11/world-glowing-minified-typed/log.txt) |
| 1.21.11 | world-glowing-obfuscated-aggressive | world_pass | yes | — / 85 | — / 8 | 0 | [log](v1-21-11/world-glowing-obfuscated-aggressive/log.txt) |
| 1.21.11 | world-glowing-obfuscated-aggressive-r3 | world_pass | yes | — / 85 | — / 8 | 0 | [log](v1-21-11/world-glowing-obfuscated-aggressive-r3/log.txt) |
| 1.21.11 | world-glowing-obfuscated-aggressive-typed | world_pass | yes | — / 85 | — / 8 | 0 | [log](v1-21-11/world-glowing-obfuscated-aggressive-typed/log.txt) |
| 1.21.11 | world-glowing-obfuscated-balanced | world_pass | yes | — / 85 | — / 8 | 0 | [log](v1-21-11/world-glowing-obfuscated-balanced/log.txt) |
| 1.21.11 | world-glowing-obfuscated-balanced-r3 | world_pass | yes | — / 85 | — / 8 | 0 | [log](v1-21-11/world-glowing-obfuscated-balanced-r3/log.txt) |
| 1.21.11 | world-glowing-obfuscated-balanced-typed | world_pass | yes | — / 85 | — / 8 | 0 | [log](v1-21-11/world-glowing-obfuscated-balanced-typed/log.txt) |
| 1.21.11 | world-glowing-obfuscated-conservative | world_pass | yes | — / 85 | — / 8 | 0 | [log](v1-21-11/world-glowing-obfuscated-conservative/log.txt) |
| 1.21.11 | world-glowing-original | world_pass | yes | 79 / 85 | 8 / 8 | — | [log](v1-21-11/world-glowing-original/log.txt), [capture](v1-21-11/world-glowing-trace/result.json) |
| 1.21.11 | world-glowing-trace | world_pass | yes | 79 / 85 | 8 / 8 | — | [log](v1-21-11/world-glowing-trace/log.txt) |
| 26.1 | minified | startup_pass | yes | 69 / 79 | 9 / 9 | 0 | [log](v26-1/minified/log.txt), [capture](v26-1/trace-minified/result.json) |
| 26.1 | minified-typed | startup_pass | yes | 69 / 79 | 9 / 9 | 0 | [log](v26-1/minified-typed/log.txt), [capture](v26-1/trace-minified-typed/result.json) |
| 26.1 | obfuscated-aggressive | startup_pass | yes | 69 / 79 | 9 / 9 | 0 | [log](v26-1/obfuscated-aggressive/log.txt), [capture](v26-1/trace-obfuscated-aggressive/result.json) |
| 26.1 | obfuscated-aggressive-r3 | startup_pass | yes | 69 / 79 | 9 / 9 | 0 | [log](v26-1/obfuscated-aggressive-r3/log.txt), [capture](v26-1/trace-obfuscated-aggressive-r3/result.json) |
| 26.1 | obfuscated-aggressive-typed | startup_pass | yes | 69 / 79 | 9 / 9 | 0 | [log](v26-1/obfuscated-aggressive-typed/log.txt), [capture](v26-1/trace-obfuscated-aggressive-typed/result.json) |
| 26.1 | obfuscated-balanced | startup_pass | yes | 69 / 79 | 9 / 9 | 0 | [log](v26-1/obfuscated-balanced/log.txt), [capture](v26-1/trace-obfuscated-balanced/result.json) |
| 26.1 | obfuscated-balanced-r3 | startup_pass | yes | 69 / 79 | 9 / 9 | 0 | [log](v26-1/obfuscated-balanced-r3/log.txt), [capture](v26-1/trace-obfuscated-balanced-r3/result.json) |
| 26.1 | obfuscated-balanced-typed | startup_pass | yes | 69 / 79 | 9 / 9 | 0 | [log](v26-1/obfuscated-balanced-typed/log.txt), [capture](v26-1/trace-obfuscated-balanced-typed/result.json) |
| 26.1 | obfuscated-conservative | startup_pass | yes | 69 / 79 | 9 / 9 | 0 | [log](v26-1/obfuscated-conservative/log.txt), [capture](v26-1/trace-obfuscated-conservative/result.json) |
| 26.1 | original | startup_pass | yes | 69 / 79 | 9 / 9 | — | [log](v26-1/original/log.txt), [capture](v26-1/trace/result.json) |
| 26.1 | trace | startup_pass | yes | 69 / 79 | 9 / 9 | — | [log](v26-1/trace/log.txt) |
| 26.1 | trace-minified | startup_pass | yes | 69 / 79 | 9 / 9 | 0 | [log](v26-1/trace-minified/log.txt) |
| 26.1 | trace-minified-typed | startup_pass | yes | 69 / 79 | 9 / 9 | 0 | [log](v26-1/trace-minified-typed/log.txt) |
| 26.1 | trace-obfuscated-aggressive | startup_pass | yes | 69 / 79 | 9 / 9 | 0 | [log](v26-1/trace-obfuscated-aggressive/log.txt) |
| 26.1 | trace-obfuscated-aggressive-r3 | startup_pass | yes | 69 / 79 | 9 / 9 | 0 | [log](v26-1/trace-obfuscated-aggressive-r3/log.txt) |
| 26.1 | trace-obfuscated-aggressive-typed | startup_pass | yes | 69 / 79 | 9 / 9 | 0 | [log](v26-1/trace-obfuscated-aggressive-typed/log.txt) |
| 26.1 | trace-obfuscated-balanced | startup_pass | yes | 69 / 79 | 9 / 9 | 0 | [log](v26-1/trace-obfuscated-balanced/log.txt) |
| 26.1 | trace-obfuscated-balanced-r3 | startup_pass | yes | 69 / 79 | 9 / 9 | 0 | [log](v26-1/trace-obfuscated-balanced-r3/log.txt) |
| 26.1 | trace-obfuscated-balanced-typed | startup_pass | yes | 69 / 79 | 9 / 9 | 0 | [log](v26-1/trace-obfuscated-balanced-typed/log.txt) |
| 26.1 | trace-obfuscated-conservative | startup_pass | yes | 69 / 79 | 9 / 9 | 0 | [log](v26-1/trace-obfuscated-conservative/log.txt) |
| 26.1 | world-glowing-minified | world_pass | yes | — / 79 | — / 9 | 0 | [log](v26-1/world-glowing-minified/log.txt) |
| 26.1 | world-glowing-minified-typed | world_pass | yes | — / 79 | — / 9 | 0 | [log](v26-1/world-glowing-minified-typed/log.txt) |
| 26.1 | world-glowing-obfuscated-aggressive | world_pass | yes | — / 79 | — / 9 | 0 | [log](v26-1/world-glowing-obfuscated-aggressive/log.txt) |
| 26.1 | world-glowing-obfuscated-aggressive-r3 | world_pass | yes | — / 79 | — / 9 | 0 | [log](v26-1/world-glowing-obfuscated-aggressive-r3/log.txt) |
| 26.1 | world-glowing-obfuscated-aggressive-typed | world_pass | yes | — / 79 | — / 9 | 0 | [log](v26-1/world-glowing-obfuscated-aggressive-typed/log.txt) |
| 26.1 | world-glowing-obfuscated-balanced | world_pass | yes | — / 79 | — / 9 | 0 | [log](v26-1/world-glowing-obfuscated-balanced/log.txt) |
| 26.1 | world-glowing-obfuscated-balanced-r3 | world_pass | yes | — / 79 | — / 9 | 0 | [log](v26-1/world-glowing-obfuscated-balanced-r3/log.txt) |
| 26.1 | world-glowing-obfuscated-balanced-typed | world_pass | yes | — / 79 | — / 9 | 0 | [log](v26-1/world-glowing-obfuscated-balanced-typed/log.txt) |
| 26.1 | world-glowing-obfuscated-conservative | world_pass | yes | — / 79 | — / 9 | 0 | [log](v26-1/world-glowing-obfuscated-conservative/log.txt) |
| 26.1 | world-glowing-original | world_pass | yes | 73 / 79 | 9 / 9 | — | [log](v26-1/world-glowing-original/log.txt), [capture](v26-1/world-glowing-trace/result.json) |
| 26.1 | world-glowing-trace | world_pass | yes | 73 / 79 | 9 / 9 | — | [log](v26-1/world-glowing-trace/log.txt) |
| 26.2 | minified | startup_pass | yes | 59 / 71 | 9 / 9 | 0 | [log](v26-2/minified/log.txt), [capture](v26-2/trace-minified/result.json) |
| 26.2 | minified-typed | startup_pass | yes | 59 / 71 | 9 / 9 | 0 | [log](v26-2/minified-typed/log.txt), [capture](v26-2/trace-minified-typed/result.json) |
| 26.2 | obfuscated-aggressive | startup_pass | yes | 59 / 71 | 9 / 9 | 0 | [log](v26-2/obfuscated-aggressive/log.txt), [capture](v26-2/trace-obfuscated-aggressive/result.json) |
| 26.2 | obfuscated-aggressive-r3 | startup_pass | yes | 59 / 71 | 9 / 9 | 0 | [log](v26-2/obfuscated-aggressive-r3/log.txt), [capture](v26-2/trace-obfuscated-aggressive-r3/result.json) |
| 26.2 | obfuscated-aggressive-typed | startup_pass | yes | 59 / 71 | 9 / 9 | 0 | [log](v26-2/obfuscated-aggressive-typed/log.txt), [capture](v26-2/trace-obfuscated-aggressive-typed/result.json) |
| 26.2 | obfuscated-balanced | startup_pass | yes | 59 / 71 | 9 / 9 | 0 | [log](v26-2/obfuscated-balanced/log.txt), [capture](v26-2/trace-obfuscated-balanced/result.json) |
| 26.2 | obfuscated-balanced-r3 | startup_pass | yes | 59 / 71 | 9 / 9 | 0 | [log](v26-2/obfuscated-balanced-r3/log.txt), [capture](v26-2/trace-obfuscated-balanced-r3/result.json) |
| 26.2 | obfuscated-balanced-typed | startup_pass | yes | 59 / 71 | 9 / 9 | 0 | [log](v26-2/obfuscated-balanced-typed/log.txt), [capture](v26-2/trace-obfuscated-balanced-typed/result.json) |
| 26.2 | obfuscated-conservative | startup_pass | yes | 59 / 71 | 9 / 9 | 0 | [log](v26-2/obfuscated-conservative/log.txt), [capture](v26-2/trace-obfuscated-conservative/result.json) |
| 26.2 | original | startup_pass | yes | 59 / 71 | 9 / 9 | — | [log](v26-2/original/log.txt), [capture](v26-2/trace/result.json) |
| 26.2 | trace | startup_pass | yes | 59 / 71 | 9 / 9 | — | [log](v26-2/trace/log.txt) |
| 26.2 | trace-minified | startup_pass | yes | 59 / 71 | 9 / 9 | 0 | [log](v26-2/trace-minified/log.txt) |
| 26.2 | trace-minified-typed | startup_pass | yes | 59 / 71 | 9 / 9 | 0 | [log](v26-2/trace-minified-typed/log.txt) |
| 26.2 | trace-obfuscated-aggressive | startup_pass | yes | 59 / 71 | 9 / 9 | 0 | [log](v26-2/trace-obfuscated-aggressive/log.txt) |
| 26.2 | trace-obfuscated-aggressive-r3 | startup_pass | yes | 59 / 71 | 9 / 9 | 0 | [log](v26-2/trace-obfuscated-aggressive-r3/log.txt) |
| 26.2 | trace-obfuscated-aggressive-typed | startup_pass | yes | 59 / 71 | 9 / 9 | 0 | [log](v26-2/trace-obfuscated-aggressive-typed/log.txt) |
| 26.2 | trace-obfuscated-balanced | startup_pass | yes | 59 / 71 | 9 / 9 | 0 | [log](v26-2/trace-obfuscated-balanced/log.txt) |
| 26.2 | trace-obfuscated-balanced-r3 | startup_pass | yes | 59 / 71 | 9 / 9 | 0 | [log](v26-2/trace-obfuscated-balanced-r3/log.txt) |
| 26.2 | trace-obfuscated-balanced-typed | startup_pass | yes | 59 / 71 | 9 / 9 | 0 | [log](v26-2/trace-obfuscated-balanced-typed/log.txt) |
| 26.2 | trace-obfuscated-conservative | startup_pass | yes | 59 / 71 | 9 / 9 | 0 | [log](v26-2/trace-obfuscated-conservative/log.txt) |
| 26.2 | world-glowing-minified | world_pass | yes | — / 71 | — / 9 | 0 | [log](v26-2/world-glowing-minified/log.txt) |
| 26.2 | world-glowing-minified-typed | world_pass | yes | — / 71 | — / 9 | 0 | [log](v26-2/world-glowing-minified-typed/log.txt) |
| 26.2 | world-glowing-obfuscated-aggressive | world_pass | yes | — / 71 | — / 9 | 0 | [log](v26-2/world-glowing-obfuscated-aggressive/log.txt) |
| 26.2 | world-glowing-obfuscated-aggressive-r3 | world_pass | yes | — / 71 | — / 9 | 0 | [log](v26-2/world-glowing-obfuscated-aggressive-r3/log.txt) |
| 26.2 | world-glowing-obfuscated-aggressive-typed | world_pass | yes | — / 71 | — / 9 | 0 | [log](v26-2/world-glowing-obfuscated-aggressive-typed/log.txt) |
| 26.2 | world-glowing-obfuscated-balanced | world_pass | yes | — / 71 | — / 9 | 0 | [log](v26-2/world-glowing-obfuscated-balanced/log.txt) |
| 26.2 | world-glowing-obfuscated-balanced-r3 | world_pass | yes | — / 71 | — / 9 | 0 | [log](v26-2/world-glowing-obfuscated-balanced-r3/log.txt) |
| 26.2 | world-glowing-obfuscated-balanced-typed | world_pass | yes | — / 71 | — / 9 | 0 | [log](v26-2/world-glowing-obfuscated-balanced-typed/log.txt) |
| 26.2 | world-glowing-obfuscated-conservative | world_pass | yes | — / 71 | — / 9 | 0 | [log](v26-2/world-glowing-obfuscated-conservative/log.txt) |
| 26.2 | world-glowing-original | world_pass | yes | 63 / 71 | 9 / 9 | — | [log](v26-2/world-glowing-original/log.txt), [capture](v26-2/world-glowing-trace/result.json) |
| 26.2 | world-glowing-trace | world_pass | yes | 63 / 71 | 9 / 9 | — | [log](v26-2/world-glowing-trace/log.txt) |
| 26.3 | minified | startup_pass | yes | 61 / 72 | 12 / 17 | 0 | [log](v26-3/minified/log.txt), [probe](v26-3/probe-fragment-minified/result.json), [probe](v26-3/probe-include-minified/result.json), [probe](v26-3/probe-vertex-minified/result.json) |
| 26.3 | minified-typed | startup_pass | yes | 61 / 72 | 12 / 17 | 0 | [log](v26-3/minified-typed/log.txt), [probe](v26-3/probe-fragment-minified-typed/result.json), [probe](v26-3/probe-include-minified-typed/result.json), [probe](v26-3/probe-vertex-minified-typed/result.json) |
| 26.3 | obfuscated-aggressive | startup_pass | yes | 61 / 72 | 12 / 17 | 0 | [log](v26-3/obfuscated-aggressive/log.txt), [probe](v26-3/probe-fragment-obfuscated-aggressive/result.json), [probe](v26-3/probe-include-obfuscated-aggressive/result.json), [probe](v26-3/probe-vertex-obfuscated-aggressive/result.json) |
| 26.3 | obfuscated-aggressive-r3 | startup_pass | yes | 61 / 72 | 12 / 17 | 0 | [log](v26-3/obfuscated-aggressive-r3/log.txt), [probe](v26-3/probe-fragment-obfuscated-aggressive-r3/result.json), [probe](v26-3/probe-include-obfuscated-aggressive-r3/result.json), [probe](v26-3/probe-vertex-obfuscated-aggressive-r3/result.json) |
| 26.3 | obfuscated-aggressive-typed | startup_pass | yes | 61 / 72 | 12 / 17 | 0 | [log](v26-3/obfuscated-aggressive-typed/log.txt), [probe](v26-3/probe-fragment-obfuscated-aggressive-typed/result.json), [probe](v26-3/probe-include-obfuscated-aggressive-typed/result.json), [probe](v26-3/probe-vertex-obfuscated-aggressive-typed/result.json) |
| 26.3 | obfuscated-balanced | startup_pass | yes | 61 / 72 | 12 / 17 | 0 | [log](v26-3/obfuscated-balanced/log.txt), [probe](v26-3/probe-fragment-obfuscated-balanced/result.json), [probe](v26-3/probe-include-obfuscated-balanced/result.json), [probe](v26-3/probe-vertex-obfuscated-balanced/result.json) |
| 26.3 | obfuscated-balanced-r3 | startup_pass | yes | 61 / 72 | 12 / 17 | 0 | [log](v26-3/obfuscated-balanced-r3/log.txt), [probe](v26-3/probe-fragment-obfuscated-balanced-r3/result.json), [probe](v26-3/probe-include-obfuscated-balanced-r3/result.json), [probe](v26-3/probe-vertex-obfuscated-balanced-r3/result.json) |
| 26.3 | obfuscated-balanced-typed | startup_pass | yes | 61 / 72 | 12 / 17 | 0 | [log](v26-3/obfuscated-balanced-typed/log.txt), [probe](v26-3/probe-fragment-obfuscated-balanced-typed/result.json), [probe](v26-3/probe-include-obfuscated-balanced-typed/result.json), [probe](v26-3/probe-vertex-obfuscated-balanced-typed/result.json) |
| 26.3 | obfuscated-conservative | startup_pass | yes | 61 / 72 | 12 / 17 | 0 | [log](v26-3/obfuscated-conservative/log.txt), [probe](v26-3/probe-fragment-obfuscated-conservative/result.json), [probe](v26-3/probe-include-obfuscated-conservative/result.json), [probe](v26-3/probe-vertex-obfuscated-conservative/result.json) |
| 26.3 | original | startup_pass | yes | 61 / 72 | 12 / 17 | — | [log](v26-3/original/log.txt), [probe](v26-3/probe-1b22b4d2f2f9/result.json), [probe](v26-3/probe-fragment/result.json), [probe](v26-3/probe-include/result.json), [probe](v26-3/probe-vertex/result.json) |
| 26.3 | probe-1b22b4d2f2f9 | client_errors (probe detected) | unconfirmed | — / 72 | — / 17 | — | [log](v26-3/probe-1b22b4d2f2f9/log.txt) |
| 26.3 | probe-fragment | client_errors (probe detected) | unconfirmed | 33 / 72 | 0 / 17 | 0 | [log](v26-3/probe-fragment/log.txt) |
| 26.3 | probe-fragment-minified | client_errors (probe detected) | unconfirmed | 33 / 72 | 0 / 17 | 0 | [log](v26-3/probe-fragment-minified/log.txt) |
| 26.3 | probe-fragment-minified-typed | client_errors (probe detected) | unconfirmed | 33 / 72 | 0 / 17 | 0 | [log](v26-3/probe-fragment-minified-typed/log.txt) |
| 26.3 | probe-fragment-obfuscated-aggressive | client_errors (probe detected) | unconfirmed | 33 / 72 | 0 / 17 | 0 | [log](v26-3/probe-fragment-obfuscated-aggressive/log.txt) |
| 26.3 | probe-fragment-obfuscated-aggressive-r3 | client_errors (probe detected) | unconfirmed | 33 / 72 | 0 / 17 | 0 | [log](v26-3/probe-fragment-obfuscated-aggressive-r3/log.txt) |
| 26.3 | probe-fragment-obfuscated-aggressive-typed | client_errors (probe detected) | unconfirmed | 33 / 72 | 0 / 17 | 0 | [log](v26-3/probe-fragment-obfuscated-aggressive-typed/log.txt) |
| 26.3 | probe-fragment-obfuscated-balanced | client_errors (probe detected) | unconfirmed | 33 / 72 | 0 / 17 | 0 | [log](v26-3/probe-fragment-obfuscated-balanced/log.txt) |
| 26.3 | probe-fragment-obfuscated-balanced-r3 | client_errors (probe detected) | unconfirmed | 33 / 72 | 0 / 17 | 0 | [log](v26-3/probe-fragment-obfuscated-balanced-r3/log.txt) |
| 26.3 | probe-fragment-obfuscated-balanced-typed | client_errors (probe detected) | unconfirmed | 33 / 72 | 0 / 17 | 0 | [log](v26-3/probe-fragment-obfuscated-balanced-typed/log.txt) |
| 26.3 | probe-fragment-obfuscated-conservative | client_errors (probe detected) | unconfirmed | 33 / 72 | 0 / 17 | 0 | [log](v26-3/probe-fragment-obfuscated-conservative/log.txt) |
| 26.3 | probe-include | client_errors (probe detected) | unconfirmed | 0 / 72 | 12 / 17 | 0 | [log](v26-3/probe-include/log.txt) |
| 26.3 | probe-include-minified | client_errors (probe detected) | unconfirmed | 0 / 72 | 12 / 17 | 0 | [log](v26-3/probe-include-minified/log.txt) |
| 26.3 | probe-include-minified-typed | client_errors (probe detected) | unconfirmed | 0 / 72 | 12 / 17 | 0 | [log](v26-3/probe-include-minified-typed/log.txt) |
| 26.3 | probe-include-obfuscated-aggressive | client_errors (probe detected) | unconfirmed | 0 / 72 | 12 / 17 | 0 | [log](v26-3/probe-include-obfuscated-aggressive/log.txt) |
| 26.3 | probe-include-obfuscated-aggressive-r3 | client_errors (probe detected) | unconfirmed | 0 / 72 | 12 / 17 | 0 | [log](v26-3/probe-include-obfuscated-aggressive-r3/log.txt) |
| 26.3 | probe-include-obfuscated-aggressive-typed | client_errors (probe detected) | unconfirmed | 0 / 72 | 12 / 17 | 0 | [log](v26-3/probe-include-obfuscated-aggressive-typed/log.txt) |
| 26.3 | probe-include-obfuscated-balanced | client_errors (probe detected) | unconfirmed | 0 / 72 | 12 / 17 | 0 | [log](v26-3/probe-include-obfuscated-balanced/log.txt) |
| 26.3 | probe-include-obfuscated-balanced-r3 | client_errors (probe detected) | unconfirmed | 0 / 72 | 12 / 17 | 0 | [log](v26-3/probe-include-obfuscated-balanced-r3/log.txt) |
| 26.3 | probe-include-obfuscated-balanced-typed | client_errors (probe detected) | unconfirmed | 0 / 72 | 12 / 17 | 0 | [log](v26-3/probe-include-obfuscated-balanced-typed/log.txt) |
| 26.3 | probe-include-obfuscated-conservative | client_errors (probe detected) | unconfirmed | 0 / 72 | 12 / 17 | 0 | [log](v26-3/probe-include-obfuscated-conservative/log.txt) |
| 26.3 | probe-vertex | client_errors (probe detected) | unconfirmed | 28 / 72 | 0 / 17 | 0 | [log](v26-3/probe-vertex/log.txt) |
| 26.3 | probe-vertex-minified | client_errors (probe detected) | unconfirmed | 28 / 72 | 0 / 17 | 0 | [log](v26-3/probe-vertex-minified/log.txt) |
| 26.3 | probe-vertex-minified-typed | client_errors (probe detected) | unconfirmed | 28 / 72 | 0 / 17 | 1 | [log](v26-3/probe-vertex-minified-typed/log.txt) |
| 26.3 | probe-vertex-obfuscated-aggressive | client_errors (probe detected) | unconfirmed | 28 / 72 | 0 / 17 | 0 | [log](v26-3/probe-vertex-obfuscated-aggressive/log.txt) |
| 26.3 | probe-vertex-obfuscated-aggressive-r3 | client_errors (probe detected) | unconfirmed | 28 / 72 | 0 / 17 | 0 | [log](v26-3/probe-vertex-obfuscated-aggressive-r3/log.txt) |
| 26.3 | probe-vertex-obfuscated-aggressive-typed | client_errors (probe detected) | unconfirmed | 28 / 72 | 0 / 17 | 0 | [log](v26-3/probe-vertex-obfuscated-aggressive-typed/log.txt) |
| 26.3 | probe-vertex-obfuscated-balanced | client_errors (probe detected) | unconfirmed | 28 / 72 | 0 / 17 | 0 | [log](v26-3/probe-vertex-obfuscated-balanced/log.txt) |
| 26.3 | probe-vertex-obfuscated-balanced-r3 | client_errors (probe detected) | unconfirmed | 28 / 72 | 0 / 17 | 0 | [log](v26-3/probe-vertex-obfuscated-balanced-r3/log.txt) |
| 26.3 | probe-vertex-obfuscated-balanced-typed | client_errors (probe detected) | unconfirmed | 28 / 72 | 0 / 17 | 0 | [log](v26-3/probe-vertex-obfuscated-balanced-typed/log.txt) |
| 26.3 | probe-vertex-obfuscated-conservative | client_errors (probe detected) | unconfirmed | 28 / 72 | 0 / 17 | 0 | [log](v26-3/probe-vertex-obfuscated-conservative/log.txt) |
| 26.3 | trace | startup_pass (capture unavailable) | yes | — / 72 | — / 17 | — | [log](v26-3/trace/log.txt) |
| 26.3 | trace-minified | startup_pass (capture unavailable) | yes | — / 72 | — / 17 | 0 | [log](v26-3/trace-minified/log.txt) |
| 26.3 | trace-minified-typed | startup_pass (capture unavailable) | yes | — / 72 | — / 17 | 0 | [log](v26-3/trace-minified-typed/log.txt) |
| 26.3 | trace-obfuscated-aggressive-r3 | startup_pass (capture unavailable) | yes | — / 72 | — / 17 | 0 | [log](v26-3/trace-obfuscated-aggressive-r3/log.txt) |
| 26.3 | trace-obfuscated-aggressive-typed | startup_pass (capture unavailable) | yes | — / 72 | — / 17 | 0 | [log](v26-3/trace-obfuscated-aggressive-typed/log.txt) |
| 26.3 | trace-obfuscated-balanced-r3 | startup_pass (capture unavailable) | yes | — / 72 | — / 17 | 0 | [log](v26-3/trace-obfuscated-balanced-r3/log.txt) |
| 26.3 | trace-obfuscated-balanced-typed | startup_pass (capture unavailable) | yes | — / 72 | — / 17 | 0 | [log](v26-3/trace-obfuscated-balanced-typed/log.txt) |
| 26.3 | world-glowing-minified | world_pass | yes | — / 72 | — / 17 | 0 | [log](v26-3/world-glowing-minified/log.txt) |
| 26.3 | world-glowing-minified-typed | world_pass | yes | — / 72 | — / 17 | 0 | [log](v26-3/world-glowing-minified-typed/log.txt) |
| 26.3 | world-glowing-obfuscated-aggressive | world_pass | yes | — / 72 | — / 17 | 0 | [log](v26-3/world-glowing-obfuscated-aggressive/log.txt) |
| 26.3 | world-glowing-obfuscated-aggressive-r3 | world_pass | yes | — / 72 | — / 17 | 0 | [log](v26-3/world-glowing-obfuscated-aggressive-r3/log.txt) |
| 26.3 | world-glowing-obfuscated-aggressive-typed | world_pass | yes | — / 72 | — / 17 | 0 | [log](v26-3/world-glowing-obfuscated-aggressive-typed/log.txt) |
| 26.3 | world-glowing-obfuscated-balanced | world_pass | yes | — / 72 | — / 17 | 0 | [log](v26-3/world-glowing-obfuscated-balanced/log.txt) |
| 26.3 | world-glowing-obfuscated-balanced-r3 | world_pass | yes | — / 72 | — / 17 | 0 | [log](v26-3/world-glowing-obfuscated-balanced-r3/log.txt) |
| 26.3 | world-glowing-obfuscated-balanced-typed | world_pass | yes | — / 72 | — / 17 | 0 | [log](v26-3/world-glowing-obfuscated-balanced-typed/log.txt) |
| 26.3 | world-glowing-obfuscated-conservative | world_pass | yes | — / 72 | — / 17 | 0 | [log](v26-3/world-glowing-obfuscated-conservative/log.txt) |
| 26.3 | world-glowing-original | world_pass | yes | — / 72 | — / 17 | — | [log](v26-3/world-glowing-original/log.txt) |

Coverage comes from separate comment-marker runs and deliberately broken shader probes. Mesa dumps show driver submission and imported text. A missing marker means the file was unobserved in this scenario. Per-run result.json files contain the paths and evidence.

## Input snapshots

- `minified-typed` used `out/runtime-packs/inputs/minified-typed-2026-11-29`, generated at commit `a165c74b9fad3a92a3f3542a795e1937a4c38f90`. 605 files differed from the archived snapshot. [SHA-256 manifest](../../out/runtime-packs/inputs/minified-typed-2026-11-29.sha256)
  All but 3 of the changed files differed only in spacing on import directives.
  The Conservative shader trees matched the archive byte for byte in all 11 versions. The existing runtime results were reused. Rename-map metadata differed in 7 versions.
- `obfuscated-aggressive` used `out/runtime-packs/inputs/obfuscated-aggressive-2026-11-29`, including the per-version rename maps. [SHA-256 manifest](../../out/runtime-packs/inputs/obfuscated-aggressive-2026-11-29.sha256)
- `obfuscated-aggressive-r3` used `out/runtime-packs/inputs/obfuscated-aggressive-r3-2026-11-29`, including the per-version rename maps, generated from an uncommitted working tree at HEAD `dd0037b9fd435a1039bafe57d8df6c361108c89d`. 21 files differed from the archived snapshot. [SHA-256 manifest](../../out/runtime-packs/inputs/obfuscated-aggressive-r3-2026-11-29.sha256)
  The Conservative shader trees matched the archive byte for byte in all 11 versions. The existing runtime results were reused. Rename-map metadata differed in 7 versions.
- `obfuscated-aggressive-typed` used `out/runtime-packs/inputs/obfuscated-aggressive-typed-2026-11-29`, including the per-version rename maps, generated at commit `a165c74b9fad3a92a3f3542a795e1937a4c38f90`. 643 files differed from the archived snapshot. [SHA-256 manifest](../../out/runtime-packs/inputs/obfuscated-aggressive-typed-2026-11-29.sha256)
- `obfuscated-balanced` used `out/runtime-packs/inputs/obfuscated-balanced-2026-11-29`, including the per-version rename maps. [SHA-256 manifest](../../out/runtime-packs/inputs/obfuscated-balanced-2026-11-29.sha256)
- `obfuscated-balanced-r3` used `out/runtime-packs/inputs/obfuscated-balanced-r3-2026-11-29`, including the per-version rename maps, generated from an uncommitted working tree at HEAD `dd0037b9fd435a1039bafe57d8df6c361108c89d`. 28 files differed from the archived snapshot. [SHA-256 manifest](../../out/runtime-packs/inputs/obfuscated-balanced-r3-2026-11-29.sha256)
  The Conservative shader trees matched the archive byte for byte in all 11 versions. The existing runtime results were reused. Rename-map metadata differed in 7 versions.
- `obfuscated-balanced-typed` used `out/runtime-packs/inputs/obfuscated-balanced-typed-2026-11-29`, including the per-version rename maps, generated at commit `a165c74b9fad3a92a3f3542a795e1937a4c38f90`. 557 files differed from the archived snapshot. [SHA-256 manifest](../../out/runtime-packs/inputs/obfuscated-balanced-typed-2026-11-29.sha256)
- `obfuscated-conservative` used `out/runtime-packs/inputs/obfuscated-conservative-2026-11-29`, including the per-version rename maps. [SHA-256 manifest](../../out/runtime-packs/inputs/obfuscated-conservative-2026-11-29.sha256)

## Title-screen coverage compared with vanilla

Equality compares the observed stage and include path sets from the historical baseline. Minecraft 26.3 uses separate Vulkan probe runs. A matched vanilla rerun is shown separately.

| Version | Minified-Typed | Aggressive | Aggressive-R3 | Aggressive-Typed | Balanced | Balanced-R3 | Balanced-Typed | Conservative |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1.21.1 | equal | equal | untested | equal | equal | equal | equal | equal |
| 1.21.2 | equal | equal | untested | equal | equal | untested | equal | equal |
| 1.21.4 | equal | equal | untested | equal | equal | untested | equal | equal |
| 1.21.5 | equal | equal | untested | equal | equal | untested | equal | equal |
| 1.21.6 | equal | equal | equal | equal | equal | equal | equal | equal |
| 1.21.7 | equal | equal | equal | equal | equal | equal | equal | equal |
| 1.21.9 | equal | equal | equal | equal | equal | equal | equal | equal |
| 1.21.11 | equal | equal | equal | equal | equal | equal | equal | equal |
| 26.1 | equal | equal | equal | equal | equal | equal | equal | equal |
| 26.2 | equal | equal | equal | equal | equal | equal | equal | equal |
| 26.3 | equal | equal | equal | equal | equal | equal | equal | equal |

The runtime exceptions report records retries, vanilla controls and the limits of the timing checks. [Runtime exceptions](obfuscated-failures.md)

## Selective snapshot reruns

Rows marked reused point to the earlier runs for identical shader trees, including their vanilla screenshot comparisons. Minified and Conservative shader trees matched their archived inputs across all 11 versions. The earlier Minified and Conservative results were reused.

| Version | Variant | Changed shaders observed / changed | Title | Trace | Coverage vs vanilla / earlier snapshot | Glowing world | Exact vs vanilla | Exact vs earlier snapshot |
| --- | --- | ---: | --- | --- | --- | --- | ---: | ---: |
| 1.21.1 | obfuscated-balanced-r3 | 1 / 1 | [startup_warnings](v1-21-1/obfuscated-balanced-r3/result.json) | [startup_warnings](v1-21-1/trace-obfuscated-balanced-r3/result.json) | equal / equal | [world_warnings](v1-21-1/world-glowing-obfuscated-balanced-r3/result.json) | 0 / 3 | 0 / 3 |
| 1.21.1 | obfuscated-aggressive-r3 | 0 / 0 | [startup_warnings (reused)](v1-21-1/obfuscated-aggressive-typed/result.json) | [startup_warnings](v1-21-1/trace-obfuscated-aggressive-typed/result.json) | equal / equal | [world_warnings](v1-21-1/world-glowing-obfuscated-aggressive-typed/result.json) | 0 / 3 | — |
| 1.21.2 | obfuscated-balanced-r3 | 0 / 0 | [startup_pass (reused)](v1-21-2/obfuscated-balanced-typed/result.json) | [startup_pass](v1-21-2/trace-obfuscated-balanced-typed/result.json) | equal / equal | [world_pass](v1-21-2/world-glowing-obfuscated-balanced-typed/result.json) | 1 / 3 | — |
| 1.21.2 | obfuscated-aggressive-r3 | 0 / 0 | [startup_pass (reused)](v1-21-2/obfuscated-aggressive-typed/result.json) | [startup_pass](v1-21-2/trace-obfuscated-aggressive-typed/result.json) | equal / equal | [world_pass](v1-21-2/world-glowing-obfuscated-aggressive-typed/result.json) | 2 / 3 | — |
| 1.21.4 | obfuscated-balanced-r3 | 0 / 0 | [startup_pass (reused)](v1-21-4/obfuscated-balanced-typed/result.json) | [startup_pass](v1-21-4/trace-obfuscated-balanced-typed/result.json) | equal / equal | [world_pass](v1-21-4/world-glowing-obfuscated-balanced-typed/result.json) | 3 / 3 | — |
| 1.21.4 | obfuscated-aggressive-r3 | 0 / 0 | [startup_pass (reused)](v1-21-4/obfuscated-aggressive-typed/result.json) | [startup_pass](v1-21-4/trace-obfuscated-aggressive-typed/result.json) | equal / equal | [world_pass](v1-21-4/world-glowing-obfuscated-aggressive-typed/result.json) | 1 / 3 | — |
| 1.21.5 | obfuscated-balanced-r3 | 0 / 0 | [startup_pass (reused)](v1-21-5/obfuscated-balanced-typed/result.json) | [startup_pass](v1-21-5/trace-obfuscated-balanced-typed/result.json) | equal / equal | [world_pass](v1-21-5/world-glowing-obfuscated-balanced-typed/result.json) | 1 / 3 | — |
| 1.21.5 | obfuscated-aggressive-r3 | 0 / 0 | [startup_pass (reused)](v1-21-5/obfuscated-aggressive-typed/result.json) | [startup_pass](v1-21-5/trace-obfuscated-aggressive-typed/result.json) | equal / equal | [world_pass](v1-21-5/world-glowing-obfuscated-aggressive-typed/result.json) | 1 / 3 | — |
| 1.21.6 | obfuscated-balanced-r3 | 1 / 1 | [startup_pass](v1-21-6/obfuscated-balanced-r3/result.json) | [startup_pass](v1-21-6/trace-obfuscated-balanced-r3/result.json) | equal / equal | [world_pass](v1-21-6/world-glowing-obfuscated-balanced-r3/result.json) | 2 / 3 | 2 / 3 |
| 1.21.6 | obfuscated-aggressive-r3 | 1 / 1 | [startup_pass](v1-21-6/obfuscated-aggressive-r3/result.json) | [startup_pass](v1-21-6/trace-obfuscated-aggressive-r3/result.json) | equal / equal | [world_pass](v1-21-6/world-glowing-obfuscated-aggressive-r3/result.json) | 2 / 3 | 3 / 3 |
| 1.21.7 | obfuscated-balanced-r3 | 1 / 1 | [startup_pass](v1-21-7/obfuscated-balanced-r3/result.json) | [startup_pass](v1-21-7/trace-obfuscated-balanced-r3/result.json) | equal / equal | [world_pass](v1-21-7/world-glowing-obfuscated-balanced-r3/result.json) | 0 / 3 | 1 / 3 |
| 1.21.7 | obfuscated-aggressive-r3 | 1 / 1 | [startup_pass](v1-21-7/obfuscated-aggressive-r3/result.json) | [startup_pass](v1-21-7/trace-obfuscated-aggressive-r3/result.json) | equal / equal | [world_pass](v1-21-7/world-glowing-obfuscated-aggressive-r3/result.json) | 0 / 3 | 0 / 3 |
| 1.21.9 | obfuscated-balanced-r3 | 2 / 4 | [startup_pass](v1-21-9/obfuscated-balanced-r3/result.json) | [startup_pass](v1-21-9/trace-obfuscated-balanced-r3/result.json) | equal / equal | [world_pass](v1-21-9/world-glowing-obfuscated-balanced-r3/result.json) | 0 / 3 | 2 / 3 |
| 1.21.9 | obfuscated-aggressive-r3 | 2 / 3 | [startup_pass](v1-21-9/obfuscated-aggressive-r3/result.json) | [startup_pass](v1-21-9/trace-obfuscated-aggressive-r3/result.json) | equal / equal | [world_pass](v1-21-9/world-glowing-obfuscated-aggressive-r3/result.json) | 0 / 3 | 3 / 3 |
| 1.21.11 | obfuscated-balanced-r3 | 3 / 5 | [startup_pass](v1-21-11/obfuscated-balanced-r3/result.json) | [startup_pass](v1-21-11/trace-obfuscated-balanced-r3/result.json) | equal / equal | [world_pass](v1-21-11/world-glowing-obfuscated-balanced-r3/result.json) | 3 / 3 | 2 / 3 |
| 1.21.11 | obfuscated-aggressive-r3 | 3 / 4 | [startup_pass](v1-21-11/obfuscated-aggressive-r3/result.json) | [startup_pass](v1-21-11/trace-obfuscated-aggressive-r3/result.json) | equal / equal | [world_pass](v1-21-11/world-glowing-obfuscated-aggressive-r3/result.json) | 2 / 3 | 3 / 3 |
| 26.1 | obfuscated-balanced-r3 | 3 / 5 | [startup_pass](v26-1/obfuscated-balanced-r3/result.json) | [startup_pass](v26-1/trace-obfuscated-balanced-r3/result.json) | equal / equal | [world_pass](v26-1/world-glowing-obfuscated-balanced-r3/result.json) | 2 / 3 | 3 / 3 |
| 26.1 | obfuscated-aggressive-r3 | 3 / 4 | [startup_pass](v26-1/obfuscated-aggressive-r3/result.json) | [startup_pass](v26-1/trace-obfuscated-aggressive-r3/result.json) | equal / equal | [world_pass](v26-1/world-glowing-obfuscated-aggressive-r3/result.json) | 1 / 3 | 1 / 3 |
| 26.2 | obfuscated-balanced-r3 | 3 / 5 | [startup_pass](v26-2/obfuscated-balanced-r3/result.json) | [startup_pass](v26-2/trace-obfuscated-balanced-r3/result.json) | equal / equal | [world_pass](v26-2/world-glowing-obfuscated-balanced-r3/result.json) | 1 / 3 | 2 / 3 |
| 26.2 | obfuscated-aggressive-r3 | 3 / 4 | [startup_pass](v26-2/obfuscated-aggressive-r3/result.json) | [startup_pass](v26-2/trace-obfuscated-aggressive-r3/result.json) | equal / equal | [world_pass](v26-2/world-glowing-obfuscated-aggressive-r3/result.json) | 3 / 3 | 3 / 3 |
| 26.3 | obfuscated-balanced-r3 | 4 / 6 | [startup_pass](v26-3/obfuscated-balanced-r3/result.json) | [startup_pass (no Mesa capture)](v26-3/trace-obfuscated-balanced-r3/result.json) | equal / equal | [world_pass](v26-3/world-glowing-obfuscated-balanced-r3/result.json) | 3 / 3 | 3 / 3 |
| 26.3 | obfuscated-aggressive-r3 | 3 / 4 | [startup_pass](v26-3/obfuscated-aggressive-r3/result.json) | [startup_pass (no Mesa capture)](v26-3/trace-obfuscated-aggressive-r3/result.json) | equal / equal | [world_pass](v26-3/world-glowing-obfuscated-aggressive-r3/result.json) | 2 / 3 | 1 / 3 |

## World scene captures

| Version | Variant | Frames | Exact vs original | Exact vs minified | Exact vs previous | Largest pixel count over tolerance within run | Largest pixel count over tolerance vs original | Largest pixel count over tolerance vs previous | Additional stages vs title screen |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1.21.1 | world-glowing-minified | [1](v1-21-1/world-glowing-minified/screenshots/frame-1.png), [2](v1-21-1/world-glowing-minified/screenshots/frame-2.png), [3](v1-21-1/world-glowing-minified/screenshots/frame-3.png) | 0 / 3 | — | — | 763 | 0 | — | — |
| 1.21.1 | world-glowing-minified-typed | [1](v1-21-1/world-glowing-minified-typed/screenshots/frame-1.png), [2](v1-21-1/world-glowing-minified-typed/screenshots/frame-2.png), [3](v1-21-1/world-glowing-minified-typed/screenshots/frame-3.png) | 0 / 3 | — | 0 / 3 | 4 | 0 | 0 | — |
| 1.21.1 | world-glowing-obfuscated-aggressive | [1](v1-21-1/world-glowing-obfuscated-aggressive/screenshots/frame-1.png), [2](v1-21-1/world-glowing-obfuscated-aggressive/screenshots/frame-2.png), [3](v1-21-1/world-glowing-obfuscated-aggressive/screenshots/frame-3.png) | 0 / 3 | 0 / 3 | — | 1090 | 0 | — | — |
| 1.21.1 | world-glowing-obfuscated-aggressive-typed | [1](v1-21-1/world-glowing-obfuscated-aggressive-typed/screenshots/frame-1.png), [2](v1-21-1/world-glowing-obfuscated-aggressive-typed/screenshots/frame-2.png), [3](v1-21-1/world-glowing-obfuscated-aggressive-typed/screenshots/frame-3.png) | 0 / 3 | 0 / 3 | 0 / 3 | 31 | 0 | 0 | — |
| 1.21.1 | world-glowing-obfuscated-balanced | [1](v1-21-1/world-glowing-obfuscated-balanced/screenshots/frame-1.png), [2](v1-21-1/world-glowing-obfuscated-balanced/screenshots/frame-2.png), [3](v1-21-1/world-glowing-obfuscated-balanced/screenshots/frame-3.png) | 0 / 3 | 1 / 3 | — | 521 | 0 | — | — |
| 1.21.1 | world-glowing-obfuscated-balanced-r3 | [1](v1-21-1/world-glowing-obfuscated-balanced-r3/screenshots/frame-1.png), [2](v1-21-1/world-glowing-obfuscated-balanced-r3/screenshots/frame-2.png), [3](v1-21-1/world-glowing-obfuscated-balanced-r3/screenshots/frame-3.png) | 0 / 3 | 0 / 3 | 0 / 3 | 31 | 0 | 0 | — |
| 1.21.1 | world-glowing-obfuscated-balanced-typed | [1](v1-21-1/world-glowing-obfuscated-balanced-typed/screenshots/frame-1.png), [2](v1-21-1/world-glowing-obfuscated-balanced-typed/screenshots/frame-2.png), [3](v1-21-1/world-glowing-obfuscated-balanced-typed/screenshots/frame-3.png) | 0 / 3 | 0 / 3 | 0 / 3 | 0 | 0 | 0 | — |
| 1.21.1 | world-glowing-obfuscated-conservative | [1](v1-21-1/world-glowing-obfuscated-conservative/screenshots/frame-1.png), [2](v1-21-1/world-glowing-obfuscated-conservative/screenshots/frame-2.png), [3](v1-21-1/world-glowing-obfuscated-conservative/screenshots/frame-3.png) | 0 / 3 | 0 / 3 | — | 767 | 0 | — | — |
| 1.21.1 | world-glowing-original | [1](v1-21-1/world-glowing-original/screenshots/frame-1.png), [2](v1-21-1/world-glowing-original/screenshots/frame-2.png), [3](v1-21-1/world-glowing-original/screenshots/frame-3.png) | — | — | — | 0 | — | — | 2 |
| 1.21.1 | world-glowing-trace | [1](v1-21-1/world-glowing-trace/screenshots/frame-1.png), [2](v1-21-1/world-glowing-trace/screenshots/frame-2.png), [3](v1-21-1/world-glowing-trace/screenshots/frame-3.png) | 0 / 3 | — | — | 1700 | 0 | — | — |
| 1.21.2 | world-glowing-minified | [1](v1-21-2/world-glowing-minified/screenshots/frame-1.png), [2](v1-21-2/world-glowing-minified/screenshots/frame-2.png), [3](v1-21-2/world-glowing-minified/screenshots/frame-3.png) | 1 / 3 | — | — | 329 | 0 | — | — |
| 1.21.2 | world-glowing-minified-typed | [1](v1-21-2/world-glowing-minified-typed/screenshots/frame-1.png), [2](v1-21-2/world-glowing-minified-typed/screenshots/frame-2.png), [3](v1-21-2/world-glowing-minified-typed/screenshots/frame-3.png) | 2 / 3 | — | 2 / 3 | 0 | 0 | 0 | — |
| 1.21.2 | world-glowing-obfuscated-aggressive | [1](v1-21-2/world-glowing-obfuscated-aggressive/screenshots/frame-1.png), [2](v1-21-2/world-glowing-obfuscated-aggressive/screenshots/frame-2.png), [3](v1-21-2/world-glowing-obfuscated-aggressive/screenshots/frame-3.png) | 1 / 3 | 3 / 3 | — | 329 | 0 | — | — |
| 1.21.2 | world-glowing-obfuscated-aggressive-typed | [1](v1-21-2/world-glowing-obfuscated-aggressive-typed/screenshots/frame-1.png), [2](v1-21-2/world-glowing-obfuscated-aggressive-typed/screenshots/frame-2.png), [3](v1-21-2/world-glowing-obfuscated-aggressive-typed/screenshots/frame-3.png) | 2 / 3 | 2 / 3 | 2 / 3 | 0 | 0 | 0 | — |
| 1.21.2 | world-glowing-obfuscated-balanced | [1](v1-21-2/world-glowing-obfuscated-balanced/screenshots/frame-1.png), [2](v1-21-2/world-glowing-obfuscated-balanced/screenshots/frame-2.png), [3](v1-21-2/world-glowing-obfuscated-balanced/screenshots/frame-3.png) | 2 / 3 | 2 / 3 | — | 0 | 0 | — | — |
| 1.21.2 | world-glowing-obfuscated-balanced-typed | [1](v1-21-2/world-glowing-obfuscated-balanced-typed/screenshots/frame-1.png), [2](v1-21-2/world-glowing-obfuscated-balanced-typed/screenshots/frame-2.png), [3](v1-21-2/world-glowing-obfuscated-balanced-typed/screenshots/frame-3.png) | 1 / 3 | 3 / 3 | 2 / 3 | 329 | 0 | 0 | — |
| 1.21.2 | world-glowing-obfuscated-conservative | [1](v1-21-2/world-glowing-obfuscated-conservative/screenshots/frame-1.png), [2](v1-21-2/world-glowing-obfuscated-conservative/screenshots/frame-2.png), [3](v1-21-2/world-glowing-obfuscated-conservative/screenshots/frame-3.png) | 2 / 3 | 2 / 3 | — | 0 | 0 | — | — |
| 1.21.2 | world-glowing-original | [1](v1-21-2/world-glowing-original/screenshots/frame-1.png), [2](v1-21-2/world-glowing-original/screenshots/frame-2.png), [3](v1-21-2/world-glowing-original/screenshots/frame-3.png) | — | — | — | 303 | — | — | 9 |
| 1.21.2 | world-glowing-trace | [1](v1-21-2/world-glowing-trace/screenshots/frame-1.png), [2](v1-21-2/world-glowing-trace/screenshots/frame-2.png), [3](v1-21-2/world-glowing-trace/screenshots/frame-3.png) | 3 / 3 | — | — | 303 | 0 | — | — |
| 1.21.4 | world-glowing-minified | [1](v1-21-4/world-glowing-minified/screenshots/frame-1.png), [2](v1-21-4/world-glowing-minified/screenshots/frame-2.png), [3](v1-21-4/world-glowing-minified/screenshots/frame-3.png) | 0 / 3 | — | — | 364 | 0 | — | — |
| 1.21.4 | world-glowing-minified-typed | [1](v1-21-4/world-glowing-minified-typed/screenshots/frame-1.png), [2](v1-21-4/world-glowing-minified-typed/screenshots/frame-2.png), [3](v1-21-4/world-glowing-minified-typed/screenshots/frame-3.png) | 0 / 3 | — | 0 / 3 | 303 | 0 | 0 | — |
| 1.21.4 | world-glowing-obfuscated-aggressive | [1](v1-21-4/world-glowing-obfuscated-aggressive/screenshots/frame-1.png), [2](v1-21-4/world-glowing-obfuscated-aggressive/screenshots/frame-2.png), [3](v1-21-4/world-glowing-obfuscated-aggressive/screenshots/frame-3.png) | 0 / 3 | 2 / 3 | — | 2750 | 0 | — | — |
| 1.21.4 | world-glowing-obfuscated-aggressive-typed | [1](v1-21-4/world-glowing-obfuscated-aggressive-typed/screenshots/frame-1.png), [2](v1-21-4/world-glowing-obfuscated-aggressive-typed/screenshots/frame-2.png), [3](v1-21-4/world-glowing-obfuscated-aggressive-typed/screenshots/frame-3.png) | 1 / 3 | 0 / 3 | 1 / 3 | 0 | 0 | 0 | — |
| 1.21.4 | world-glowing-obfuscated-balanced | [1](v1-21-4/world-glowing-obfuscated-balanced/screenshots/frame-1.png), [2](v1-21-4/world-glowing-obfuscated-balanced/screenshots/frame-2.png), [3](v1-21-4/world-glowing-obfuscated-balanced/screenshots/frame-3.png) | 0 / 3 | 1 / 3 | — | 3474 | 303 | — | — |
| 1.21.4 | world-glowing-obfuscated-balanced-typed | [1](v1-21-4/world-glowing-obfuscated-balanced-typed/screenshots/frame-1.png), [2](v1-21-4/world-glowing-obfuscated-balanced-typed/screenshots/frame-2.png), [3](v1-21-4/world-glowing-obfuscated-balanced-typed/screenshots/frame-3.png) | 3 / 3 | 0 / 3 | 0 / 3 | 329 | 0 | 303 | — |
| 1.21.4 | world-glowing-obfuscated-conservative | [1](v1-21-4/world-glowing-obfuscated-conservative/screenshots/frame-1.png), [2](v1-21-4/world-glowing-obfuscated-conservative/screenshots/frame-2.png), [3](v1-21-4/world-glowing-obfuscated-conservative/screenshots/frame-3.png) | 0 / 3 | 2 / 3 | — | 2750 | 0 | — | — |
| 1.21.4 | world-glowing-original | [1](v1-21-4/world-glowing-original/screenshots/frame-1.png), [2](v1-21-4/world-glowing-original/screenshots/frame-2.png), [3](v1-21-4/world-glowing-original/screenshots/frame-3.png) | — | — | — | 329 | — | — | 0 |
| 1.21.4 | world-glowing-trace | [1](v1-21-4/world-glowing-trace/screenshots/frame-1.png), [2](v1-21-4/world-glowing-trace/screenshots/frame-2.png), [3](v1-21-4/world-glowing-trace/screenshots/frame-3.png) | 0 / 3 | — | — | 303 | 0 | — | — |
| 1.21.4 | world-minified | [1](v1-21-4/world-minified/screenshots/frame-1.png), [2](v1-21-4/world-minified/screenshots/frame-2.png), [3](v1-21-4/world-minified/screenshots/frame-3.png) | 3 / 3 | — | — | 329 | 0 | — | 0 |
| 1.21.4 | world-original | [1](v1-21-4/world-original/screenshots/frame-1.png), [2](v1-21-4/world-original/screenshots/frame-2.png), [3](v1-21-4/world-original/screenshots/frame-3.png) | — | — | — | 329 | — | — | 0 |
| 1.21.4 | world-trace | [1](v1-21-4/world-trace/screenshots/frame-1.png), [2](v1-21-4/world-trace/screenshots/frame-2.png), [3](v1-21-4/world-trace/screenshots/frame-3.png) | — | — | — | 329 | — | — | — |
| 1.21.4 | world-trace-minified | [1](v1-21-4/world-trace-minified/screenshots/frame-1.png), [2](v1-21-4/world-trace-minified/screenshots/frame-2.png), [3](v1-21-4/world-trace-minified/screenshots/frame-3.png) | 2 / 3 | — | — | 329 | 0 | — | — |
| 1.21.5 | world-glowing-minified | [1](v1-21-5/world-glowing-minified/screenshots/frame-1.png), [2](v1-21-5/world-glowing-minified/screenshots/frame-2.png), [3](v1-21-5/world-glowing-minified/screenshots/frame-3.png) | 1 / 3 | — | — | 303 | 0 | — | — |
| 1.21.5 | world-glowing-minified-typed | [1](v1-21-5/world-glowing-minified-typed/screenshots/frame-1.png), [2](v1-21-5/world-glowing-minified-typed/screenshots/frame-2.png), [3](v1-21-5/world-glowing-minified-typed/screenshots/frame-3.png) | 1 / 3 | — | 3 / 3 | 303 | 0 | 0 | — |
| 1.21.5 | world-glowing-obfuscated-aggressive | [1](v1-21-5/world-glowing-obfuscated-aggressive/screenshots/frame-1.png), [2](v1-21-5/world-glowing-obfuscated-aggressive/screenshots/frame-2.png), [3](v1-21-5/world-glowing-obfuscated-aggressive/screenshots/frame-3.png) | 1 / 3 | 2 / 3 | — | 0 | 0 | — | — |
| 1.21.5 | world-glowing-obfuscated-aggressive-typed | [1](v1-21-5/world-glowing-obfuscated-aggressive-typed/screenshots/frame-1.png), [2](v1-21-5/world-glowing-obfuscated-aggressive-typed/screenshots/frame-2.png), [3](v1-21-5/world-glowing-obfuscated-aggressive-typed/screenshots/frame-3.png) | 1 / 3 | 3 / 3 | 2 / 3 | 303 | 0 | 0 | — |
| 1.21.5 | world-glowing-obfuscated-balanced | [1](v1-21-5/world-glowing-obfuscated-balanced/screenshots/frame-1.png), [2](v1-21-5/world-glowing-obfuscated-balanced/screenshots/frame-2.png), [3](v1-21-5/world-glowing-obfuscated-balanced/screenshots/frame-3.png) | 1 / 3 | 3 / 3 | — | 303 | 0 | — | — |
| 1.21.5 | world-glowing-obfuscated-balanced-typed | [1](v1-21-5/world-glowing-obfuscated-balanced-typed/screenshots/frame-1.png), [2](v1-21-5/world-glowing-obfuscated-balanced-typed/screenshots/frame-2.png), [3](v1-21-5/world-glowing-obfuscated-balanced-typed/screenshots/frame-3.png) | 1 / 3 | 3 / 3 | 3 / 3 | 303 | 0 | 0 | — |
| 1.21.5 | world-glowing-obfuscated-conservative | [1](v1-21-5/world-glowing-obfuscated-conservative/screenshots/frame-1.png), [2](v1-21-5/world-glowing-obfuscated-conservative/screenshots/frame-2.png), [3](v1-21-5/world-glowing-obfuscated-conservative/screenshots/frame-3.png) | 1 / 3 | 3 / 3 | — | 303 | 0 | — | — |
| 1.21.5 | world-glowing-original | [1](v1-21-5/world-glowing-original/screenshots/frame-1.png), [2](v1-21-5/world-glowing-original/screenshots/frame-2.png), [3](v1-21-5/world-glowing-original/screenshots/frame-3.png) | — | — | — | 2750 | — | — | 9 |
| 1.21.5 | world-glowing-trace | [1](v1-21-5/world-glowing-trace/screenshots/frame-1.png), [2](v1-21-5/world-glowing-trace/screenshots/frame-2.png), [3](v1-21-5/world-glowing-trace/screenshots/frame-3.png) | 2 / 3 | — | — | 303 | 0 | — | — |
| 1.21.5 | world-minified | [1](v1-21-5/world-minified/screenshots/frame-1.png), [2](v1-21-5/world-minified/screenshots/frame-2.png), [3](v1-21-5/world-minified/screenshots/frame-3.png) | 3 / 3 | — | — | 329 | 0 | — | 9 |
| 1.21.5 | world-original | [1](v1-21-5/world-original/screenshots/frame-1.png), [2](v1-21-5/world-original/screenshots/frame-2.png), [3](v1-21-5/world-original/screenshots/frame-3.png) | — | — | — | 329 | — | — | 9 |
| 1.21.5 | world-trace | [1](v1-21-5/world-trace/screenshots/frame-1.png), [2](v1-21-5/world-trace/screenshots/frame-2.png), [3](v1-21-5/world-trace/screenshots/frame-3.png) | — | — | — | 329 | — | — | — |
| 1.21.5 | world-trace-minified | [1](v1-21-5/world-trace-minified/screenshots/frame-1.png), [2](v1-21-5/world-trace-minified/screenshots/frame-2.png), [3](v1-21-5/world-trace-minified/screenshots/frame-3.png) | 2 / 3 | — | — | 0 | 0 | — | — |
| 1.21.6 | world-glowing-minified | [1](v1-21-6/world-glowing-minified/screenshots/frame-1.png), [2](v1-21-6/world-glowing-minified/screenshots/frame-2.png), [3](v1-21-6/world-glowing-minified/screenshots/frame-3.png) | 1 / 3 | — | — | 2750 | 0 | — | — |
| 1.21.6 | world-glowing-minified-typed | [1](v1-21-6/world-glowing-minified-typed/screenshots/frame-1.png), [2](v1-21-6/world-glowing-minified-typed/screenshots/frame-2.png), [3](v1-21-6/world-glowing-minified-typed/screenshots/frame-3.png) | 2 / 3 | — | 1 / 3 | 303 | 0 | 0 | — |
| 1.21.6 | world-glowing-obfuscated-aggressive | [1](v1-21-6/world-glowing-obfuscated-aggressive/screenshots/frame-1.png), [2](v1-21-6/world-glowing-obfuscated-aggressive/screenshots/frame-2.png), [3](v1-21-6/world-glowing-obfuscated-aggressive/screenshots/frame-3.png) | 0 / 3 | 2 / 3 | — | 364 | 0 | — | — |
| 1.21.6 | world-glowing-obfuscated-aggressive-r3 | [1](v1-21-6/world-glowing-obfuscated-aggressive-r3/screenshots/frame-1.png), [2](v1-21-6/world-glowing-obfuscated-aggressive-r3/screenshots/frame-2.png), [3](v1-21-6/world-glowing-obfuscated-aggressive-r3/screenshots/frame-3.png) | 2 / 3 | 1 / 3 | 3 / 3 | 303 | 0 | 0 | — |
| 1.21.6 | world-glowing-obfuscated-aggressive-typed | [1](v1-21-6/world-glowing-obfuscated-aggressive-typed/screenshots/frame-1.png), [2](v1-21-6/world-glowing-obfuscated-aggressive-typed/screenshots/frame-2.png), [3](v1-21-6/world-glowing-obfuscated-aggressive-typed/screenshots/frame-3.png) | 2 / 3 | 1 / 3 | 0 / 3 | 303 | 0 | 0 | — |
| 1.21.6 | world-glowing-obfuscated-balanced | [1](v1-21-6/world-glowing-obfuscated-balanced/screenshots/frame-1.png), [2](v1-21-6/world-glowing-obfuscated-balanced/screenshots/frame-2.png), [3](v1-21-6/world-glowing-obfuscated-balanced/screenshots/frame-3.png) | 2 / 3 | 1 / 3 | — | 303 | 0 | — | — |
| 1.21.6 | world-glowing-obfuscated-balanced-r3 | [1](v1-21-6/world-glowing-obfuscated-balanced-r3/screenshots/frame-1.png), [2](v1-21-6/world-glowing-obfuscated-balanced-r3/screenshots/frame-2.png), [3](v1-21-6/world-glowing-obfuscated-balanced-r3/screenshots/frame-3.png) | 2 / 3 | 0 / 3 | 2 / 3 | 329 | 0 | 0 | — |
| 1.21.6 | world-glowing-obfuscated-balanced-typed | [1](v1-21-6/world-glowing-obfuscated-balanced-typed/screenshots/frame-1.png), [2](v1-21-6/world-glowing-obfuscated-balanced-typed/screenshots/frame-2.png), [3](v1-21-6/world-glowing-obfuscated-balanced-typed/screenshots/frame-3.png) | 3 / 3 | 1 / 3 | 2 / 3 | 0 | 0 | 0 | — |
| 1.21.6 | world-glowing-obfuscated-conservative | [1](v1-21-6/world-glowing-obfuscated-conservative/screenshots/frame-1.png), [2](v1-21-6/world-glowing-obfuscated-conservative/screenshots/frame-2.png), [3](v1-21-6/world-glowing-obfuscated-conservative/screenshots/frame-3.png) | 0 / 3 | 2 / 3 | — | 364 | 0 | — | — |
| 1.21.6 | world-glowing-original | [1](v1-21-6/world-glowing-original/screenshots/frame-1.png), [2](v1-21-6/world-glowing-original/screenshots/frame-2.png), [3](v1-21-6/world-glowing-original/screenshots/frame-3.png) | — | — | — | 0 | — | — | 9 |
| 1.21.6 | world-glowing-trace | [1](v1-21-6/world-glowing-trace/screenshots/frame-1.png), [2](v1-21-6/world-glowing-trace/screenshots/frame-2.png), [3](v1-21-6/world-glowing-trace/screenshots/frame-3.png) | 1 / 3 | — | — | 2750 | 0 | — | — |
| 1.21.7 | world-glowing-minified | [1](v1-21-7/world-glowing-minified/screenshots/frame-1.png), [2](v1-21-7/world-glowing-minified/screenshots/frame-2.png), [3](v1-21-7/world-glowing-minified/screenshots/frame-3.png) | 0 / 3 | — | — | 303 | 0 | — | — |
| 1.21.7 | world-glowing-minified-typed | [1](v1-21-7/world-glowing-minified-typed/screenshots/frame-1.png), [2](v1-21-7/world-glowing-minified-typed/screenshots/frame-2.png), [3](v1-21-7/world-glowing-minified-typed/screenshots/frame-3.png) | 0 / 3 | — | 3 / 3 | 303 | 0 | 0 | — |
| 1.21.7 | world-glowing-obfuscated-aggressive | [1](v1-21-7/world-glowing-obfuscated-aggressive/screenshots/frame-1.png), [2](v1-21-7/world-glowing-obfuscated-aggressive/screenshots/frame-2.png), [3](v1-21-7/world-glowing-obfuscated-aggressive/screenshots/frame-3.png) | 1 / 3 | 2 / 3 | — | 0 | 0 | — | — |
| 1.21.7 | world-glowing-obfuscated-aggressive-r3 | [1](v1-21-7/world-glowing-obfuscated-aggressive-r3/screenshots/frame-1.png), [2](v1-21-7/world-glowing-obfuscated-aggressive-r3/screenshots/frame-2.png), [3](v1-21-7/world-glowing-obfuscated-aggressive-r3/screenshots/frame-3.png) | 0 / 3 | 0 / 3 | 0 / 3 | 364 | 0 | 0 | — |
| 1.21.7 | world-glowing-obfuscated-aggressive-typed | [1](v1-21-7/world-glowing-obfuscated-aggressive-typed/screenshots/frame-1.png), [2](v1-21-7/world-glowing-obfuscated-aggressive-typed/screenshots/frame-2.png), [3](v1-21-7/world-glowing-obfuscated-aggressive-typed/screenshots/frame-3.png) | 0 / 3 | 3 / 3 | 2 / 3 | 303 | 0 | 0 | — |
| 1.21.7 | world-glowing-obfuscated-balanced | [1](v1-21-7/world-glowing-obfuscated-balanced/screenshots/frame-1.png), [2](v1-21-7/world-glowing-obfuscated-balanced/screenshots/frame-2.png), [3](v1-21-7/world-glowing-obfuscated-balanced/screenshots/frame-3.png) | 1 / 3 | 2 / 3 | — | 0 | 0 | — | — |
| 1.21.7 | world-glowing-obfuscated-balanced-r3 | [1](v1-21-7/world-glowing-obfuscated-balanced-r3/screenshots/frame-1.png), [2](v1-21-7/world-glowing-obfuscated-balanced-r3/screenshots/frame-2.png), [3](v1-21-7/world-glowing-obfuscated-balanced-r3/screenshots/frame-3.png) | 0 / 3 | 3 / 3 | 1 / 3 | 303 | 0 | 0 | — |
| 1.21.7 | world-glowing-obfuscated-balanced-typed | [1](v1-21-7/world-glowing-obfuscated-balanced-typed/screenshots/frame-1.png), [2](v1-21-7/world-glowing-obfuscated-balanced-typed/screenshots/frame-2.png), [3](v1-21-7/world-glowing-obfuscated-balanced-typed/screenshots/frame-3.png) | 0 / 3 | 1 / 3 | 1 / 3 | 2750 | 0 | 0 | — |
| 1.21.7 | world-glowing-obfuscated-conservative | [1](v1-21-7/world-glowing-obfuscated-conservative/screenshots/frame-1.png), [2](v1-21-7/world-glowing-obfuscated-conservative/screenshots/frame-2.png), [3](v1-21-7/world-glowing-obfuscated-conservative/screenshots/frame-3.png) | 0 / 3 | 3 / 3 | — | 303 | 0 | — | — |
| 1.21.7 | world-glowing-original | [1](v1-21-7/world-glowing-original/screenshots/frame-1.png), [2](v1-21-7/world-glowing-original/screenshots/frame-2.png), [3](v1-21-7/world-glowing-original/screenshots/frame-3.png) | — | — | — | 329 | — | — | 9 |
| 1.21.7 | world-glowing-trace | [1](v1-21-7/world-glowing-trace/screenshots/frame-1.png), [2](v1-21-7/world-glowing-trace/screenshots/frame-2.png), [3](v1-21-7/world-glowing-trace/screenshots/frame-3.png) | 0 / 3 | — | — | 2750 | 0 | — | — |
| 1.21.9 | world-glowing-minified | [1](v1-21-9/world-glowing-minified/screenshots/frame-1.png), [2](v1-21-9/world-glowing-minified/screenshots/frame-2.png), [3](v1-21-9/world-glowing-minified/screenshots/frame-3.png) | 0 / 3 | — | — | 303 | 0 | — | — |
| 1.21.9 | world-glowing-minified-typed | [1](v1-21-9/world-glowing-minified-typed/screenshots/frame-1.png), [2](v1-21-9/world-glowing-minified-typed/screenshots/frame-2.png), [3](v1-21-9/world-glowing-minified-typed/screenshots/frame-3.png) | 0 / 3 | — | 2 / 3 | 303 | 0 | 0 | — |
| 1.21.9 | world-glowing-obfuscated-aggressive | [1](v1-21-9/world-glowing-obfuscated-aggressive/screenshots/frame-1.png), [2](v1-21-9/world-glowing-obfuscated-aggressive/screenshots/frame-2.png), [3](v1-21-9/world-glowing-obfuscated-aggressive/screenshots/frame-3.png) | 0 / 3 | 1 / 3 | — | 2750 | 373 | — | — |
| 1.21.9 | world-glowing-obfuscated-aggressive-r3 | [1](v1-21-9/world-glowing-obfuscated-aggressive-r3/screenshots/frame-1.png), [2](v1-21-9/world-glowing-obfuscated-aggressive-r3/screenshots/frame-2.png), [3](v1-21-9/world-glowing-obfuscated-aggressive-r3/screenshots/frame-3.png) | 0 / 3 | 3 / 3 | 3 / 3 | 303 | 0 | 0 | — |
| 1.21.9 | world-glowing-obfuscated-aggressive-typed | [1](v1-21-9/world-glowing-obfuscated-aggressive-typed/screenshots/frame-1.png), [2](v1-21-9/world-glowing-obfuscated-aggressive-typed/screenshots/frame-2.png), [3](v1-21-9/world-glowing-obfuscated-aggressive-typed/screenshots/frame-3.png) | 0 / 3 | 3 / 3 | 1 / 3 | 303 | 0 | 0 | — |
| 1.21.9 | world-glowing-obfuscated-balanced | [1](v1-21-9/world-glowing-obfuscated-balanced/screenshots/frame-1.png), [2](v1-21-9/world-glowing-obfuscated-balanced/screenshots/frame-2.png), [3](v1-21-9/world-glowing-obfuscated-balanced/screenshots/frame-3.png) | 0 / 3 | 2 / 3 | — | 303 | 0 | — | — |
| 1.21.9 | world-glowing-obfuscated-balanced-r3 | [1](v1-21-9/world-glowing-obfuscated-balanced-r3/screenshots/frame-1.png), [2](v1-21-9/world-glowing-obfuscated-balanced-r3/screenshots/frame-2.png), [3](v1-21-9/world-glowing-obfuscated-balanced-r3/screenshots/frame-3.png) | 0 / 3 | 3 / 3 | 2 / 3 | 303 | 0 | 0 | — |
| 1.21.9 | world-glowing-obfuscated-balanced-typed | [1](v1-21-9/world-glowing-obfuscated-balanced-typed/screenshots/frame-1.png), [2](v1-21-9/world-glowing-obfuscated-balanced-typed/screenshots/frame-2.png), [3](v1-21-9/world-glowing-obfuscated-balanced-typed/screenshots/frame-3.png) | 0 / 3 | 2 / 3 | 1 / 3 | 0 | 0 | 0 | — |
| 1.21.9 | world-glowing-obfuscated-conservative | [1](v1-21-9/world-glowing-obfuscated-conservative/screenshots/frame-1.png), [2](v1-21-9/world-glowing-obfuscated-conservative/screenshots/frame-2.png), [3](v1-21-9/world-glowing-obfuscated-conservative/screenshots/frame-3.png) | 0 / 3 | 1 / 3 | — | 2750 | 373 | — | — |
| 1.21.9 | world-glowing-original | [1](v1-21-9/world-glowing-original/screenshots/frame-1.png), [2](v1-21-9/world-glowing-original/screenshots/frame-2.png), [3](v1-21-9/world-glowing-original/screenshots/frame-3.png) | — | — | — | 0 | — | — | 5 |
| 1.21.9 | world-glowing-trace | [1](v1-21-9/world-glowing-trace/screenshots/frame-1.png), [2](v1-21-9/world-glowing-trace/screenshots/frame-2.png), [3](v1-21-9/world-glowing-trace/screenshots/frame-3.png) | 0 / 3 | — | — | 303 | 0 | — | — |
| 1.21.11 | world-glowing-minified | [1](v1-21-11/world-glowing-minified/screenshots/frame-1.png), [2](v1-21-11/world-glowing-minified/screenshots/frame-2.png), [3](v1-21-11/world-glowing-minified/screenshots/frame-3.png) | 1 / 3 | — | — | 300 | 0 | — | — |
| 1.21.11 | world-glowing-minified-typed | [1](v1-21-11/world-glowing-minified-typed/screenshots/frame-1.png), [2](v1-21-11/world-glowing-minified-typed/screenshots/frame-2.png), [3](v1-21-11/world-glowing-minified-typed/screenshots/frame-3.png) | 3 / 3 | — | 1 / 3 | 337 | 0 | 0 | — |
| 1.21.11 | world-glowing-obfuscated-aggressive | [1](v1-21-11/world-glowing-obfuscated-aggressive/screenshots/frame-1.png), [2](v1-21-11/world-glowing-obfuscated-aggressive/screenshots/frame-2.png), [3](v1-21-11/world-glowing-obfuscated-aggressive/screenshots/frame-3.png) | 2 / 3 | 2 / 3 | — | 0 | 0 | — | — |
| 1.21.11 | world-glowing-obfuscated-aggressive-r3 | [1](v1-21-11/world-glowing-obfuscated-aggressive-r3/screenshots/frame-1.png), [2](v1-21-11/world-glowing-obfuscated-aggressive-r3/screenshots/frame-2.png), [3](v1-21-11/world-glowing-obfuscated-aggressive-r3/screenshots/frame-3.png) | 2 / 3 | 2 / 3 | 3 / 3 | 0 | 0 | 0 | — |
| 1.21.11 | world-glowing-obfuscated-aggressive-typed | [1](v1-21-11/world-glowing-obfuscated-aggressive-typed/screenshots/frame-1.png), [2](v1-21-11/world-glowing-obfuscated-aggressive-typed/screenshots/frame-2.png), [3](v1-21-11/world-glowing-obfuscated-aggressive-typed/screenshots/frame-3.png) | 2 / 3 | 2 / 3 | 3 / 3 | 0 | 0 | 0 | — |
| 1.21.11 | world-glowing-obfuscated-balanced | [1](v1-21-11/world-glowing-obfuscated-balanced/screenshots/frame-1.png), [2](v1-21-11/world-glowing-obfuscated-balanced/screenshots/frame-2.png), [3](v1-21-11/world-glowing-obfuscated-balanced/screenshots/frame-3.png) | 2 / 3 | 2 / 3 | — | 0 | 0 | — | — |
| 1.21.11 | world-glowing-obfuscated-balanced-r3 | [1](v1-21-11/world-glowing-obfuscated-balanced-r3/screenshots/frame-1.png), [2](v1-21-11/world-glowing-obfuscated-balanced-r3/screenshots/frame-2.png), [3](v1-21-11/world-glowing-obfuscated-balanced-r3/screenshots/frame-3.png) | 3 / 3 | 1 / 3 | 2 / 3 | 337 | 0 | 0 | — |
| 1.21.11 | world-glowing-obfuscated-balanced-typed | [1](v1-21-11/world-glowing-obfuscated-balanced-typed/screenshots/frame-1.png), [2](v1-21-11/world-glowing-obfuscated-balanced-typed/screenshots/frame-2.png), [3](v1-21-11/world-glowing-obfuscated-balanced-typed/screenshots/frame-3.png) | 2 / 3 | 2 / 3 | 3 / 3 | 0 | 0 | 0 | — |
| 1.21.11 | world-glowing-obfuscated-conservative | [1](v1-21-11/world-glowing-obfuscated-conservative/screenshots/frame-1.png), [2](v1-21-11/world-glowing-obfuscated-conservative/screenshots/frame-2.png), [3](v1-21-11/world-glowing-obfuscated-conservative/screenshots/frame-3.png) | 1 / 3 | 3 / 3 | — | 300 | 0 | — | — |
| 1.21.11 | world-glowing-original | [1](v1-21-11/world-glowing-original/screenshots/frame-1.png), [2](v1-21-11/world-glowing-original/screenshots/frame-2.png), [3](v1-21-11/world-glowing-original/screenshots/frame-3.png) | — | — | — | 337 | — | — | 4 |
| 1.21.11 | world-glowing-trace | [1](v1-21-11/world-glowing-trace/screenshots/frame-1.png), [2](v1-21-11/world-glowing-trace/screenshots/frame-2.png), [3](v1-21-11/world-glowing-trace/screenshots/frame-3.png) | 0 / 3 | — | — | 2768 | 0 | — | — |
| 26.1 | world-glowing-minified | [1](v26-1/world-glowing-minified/screenshots/frame-1.png), [2](v26-1/world-glowing-minified/screenshots/frame-2.png), [3](v26-1/world-glowing-minified/screenshots/frame-3.png) | 1 / 3 | — | — | 337 | 0 | — | — |
| 26.1 | world-glowing-minified-typed | [1](v26-1/world-glowing-minified-typed/screenshots/frame-1.png), [2](v26-1/world-glowing-minified-typed/screenshots/frame-2.png), [3](v26-1/world-glowing-minified-typed/screenshots/frame-3.png) | 2 / 3 | — | 2 / 3 | 0 | 0 | 0 | — |
| 26.1 | world-glowing-obfuscated-aggressive | [1](v26-1/world-glowing-obfuscated-aggressive/screenshots/frame-1.png), [2](v26-1/world-glowing-obfuscated-aggressive/screenshots/frame-2.png), [3](v26-1/world-glowing-obfuscated-aggressive/screenshots/frame-3.png) | 1 / 3 | 3 / 3 | — | 337 | 0 | — | — |
| 26.1 | world-glowing-obfuscated-aggressive-r3 | [1](v26-1/world-glowing-obfuscated-aggressive-r3/screenshots/frame-1.png), [2](v26-1/world-glowing-obfuscated-aggressive-r3/screenshots/frame-2.png), [3](v26-1/world-glowing-obfuscated-aggressive-r3/screenshots/frame-3.png) | 1 / 3 | 3 / 3 | 1 / 3 | 337 | 0 | 0 | — |
| 26.1 | world-glowing-obfuscated-aggressive-typed | [1](v26-1/world-glowing-obfuscated-aggressive-typed/screenshots/frame-1.png), [2](v26-1/world-glowing-obfuscated-aggressive-typed/screenshots/frame-2.png), [3](v26-1/world-glowing-obfuscated-aggressive-typed/screenshots/frame-3.png) | 3 / 3 | 1 / 3 | 1 / 3 | 300 | 0 | 0 | — |
| 26.1 | world-glowing-obfuscated-balanced | [1](v26-1/world-glowing-obfuscated-balanced/screenshots/frame-1.png), [2](v26-1/world-glowing-obfuscated-balanced/screenshots/frame-2.png), [3](v26-1/world-glowing-obfuscated-balanced/screenshots/frame-3.png) | 2 / 3 | 2 / 3 | — | 0 | 0 | — | — |
| 26.1 | world-glowing-obfuscated-balanced-r3 | [1](v26-1/world-glowing-obfuscated-balanced-r3/screenshots/frame-1.png), [2](v26-1/world-glowing-obfuscated-balanced-r3/screenshots/frame-2.png), [3](v26-1/world-glowing-obfuscated-balanced-r3/screenshots/frame-3.png) | 2 / 3 | 2 / 3 | 3 / 3 | 0 | 0 | 0 | — |
| 26.1 | world-glowing-obfuscated-balanced-typed | [1](v26-1/world-glowing-obfuscated-balanced-typed/screenshots/frame-1.png), [2](v26-1/world-glowing-obfuscated-balanced-typed/screenshots/frame-2.png), [3](v26-1/world-glowing-obfuscated-balanced-typed/screenshots/frame-3.png) | 2 / 3 | 2 / 3 | 3 / 3 | 0 | 0 | 0 | — |
| 26.1 | world-glowing-obfuscated-conservative | [1](v26-1/world-glowing-obfuscated-conservative/screenshots/frame-1.png), [2](v26-1/world-glowing-obfuscated-conservative/screenshots/frame-2.png), [3](v26-1/world-glowing-obfuscated-conservative/screenshots/frame-3.png) | 3 / 3 | 1 / 3 | — | 300 | 0 | — | — |
| 26.1 | world-glowing-original | [1](v26-1/world-glowing-original/screenshots/frame-1.png), [2](v26-1/world-glowing-original/screenshots/frame-2.png), [3](v26-1/world-glowing-original/screenshots/frame-3.png) | — | — | — | 300 | — | — | 4 |
| 26.1 | world-glowing-trace | [1](v26-1/world-glowing-trace/screenshots/frame-1.png), [2](v26-1/world-glowing-trace/screenshots/frame-2.png), [3](v26-1/world-glowing-trace/screenshots/frame-3.png) | 3 / 3 | — | — | 300 | 0 | — | — |
| 26.2 | world-glowing-minified | [1](v26-2/world-glowing-minified/screenshots/frame-1.png), [2](v26-2/world-glowing-minified/screenshots/frame-2.png), [3](v26-2/world-glowing-minified/screenshots/frame-3.png) | 2 / 3 | — | — | 337 | 0 | — | — |
| 26.2 | world-glowing-minified-typed | [1](v26-2/world-glowing-minified-typed/screenshots/frame-1.png), [2](v26-2/world-glowing-minified-typed/screenshots/frame-2.png), [3](v26-2/world-glowing-minified-typed/screenshots/frame-3.png) | 1 / 3 | — | 2 / 3 | 337 | 0 | 0 | — |
| 26.2 | world-glowing-obfuscated-aggressive | [1](v26-2/world-glowing-obfuscated-aggressive/screenshots/frame-1.png), [2](v26-2/world-glowing-obfuscated-aggressive/screenshots/frame-2.png), [3](v26-2/world-glowing-obfuscated-aggressive/screenshots/frame-3.png) | 2 / 3 | 3 / 3 | — | 337 | 0 | — | — |
| 26.2 | world-glowing-obfuscated-aggressive-r3 | [1](v26-2/world-glowing-obfuscated-aggressive-r3/screenshots/frame-1.png), [2](v26-2/world-glowing-obfuscated-aggressive-r3/screenshots/frame-2.png), [3](v26-2/world-glowing-obfuscated-aggressive-r3/screenshots/frame-3.png) | 3 / 3 | 2 / 3 | 3 / 3 | 0 | 0 | 0 | — |
| 26.2 | world-glowing-obfuscated-aggressive-typed | [1](v26-2/world-glowing-obfuscated-aggressive-typed/screenshots/frame-1.png), [2](v26-2/world-glowing-obfuscated-aggressive-typed/screenshots/frame-2.png), [3](v26-2/world-glowing-obfuscated-aggressive-typed/screenshots/frame-3.png) | 3 / 3 | 2 / 3 | 2 / 3 | 0 | 0 | 0 | — |
| 26.2 | world-glowing-obfuscated-balanced | [1](v26-2/world-glowing-obfuscated-balanced/screenshots/frame-1.png), [2](v26-2/world-glowing-obfuscated-balanced/screenshots/frame-2.png), [3](v26-2/world-glowing-obfuscated-balanced/screenshots/frame-3.png) | 1 / 3 | 2 / 3 | — | 337 | 0 | — | — |
| 26.2 | world-glowing-obfuscated-balanced-r3 | [1](v26-2/world-glowing-obfuscated-balanced-r3/screenshots/frame-1.png), [2](v26-2/world-glowing-obfuscated-balanced-r3/screenshots/frame-2.png), [3](v26-2/world-glowing-obfuscated-balanced-r3/screenshots/frame-3.png) | 1 / 3 | 2 / 3 | 2 / 3 | 337 | 0 | 0 | — |
| 26.2 | world-glowing-obfuscated-balanced-typed | [1](v26-2/world-glowing-obfuscated-balanced-typed/screenshots/frame-1.png), [2](v26-2/world-glowing-obfuscated-balanced-typed/screenshots/frame-2.png), [3](v26-2/world-glowing-obfuscated-balanced-typed/screenshots/frame-3.png) | 2 / 3 | 3 / 3 | 2 / 3 | 337 | 0 | 0 | — |
| 26.2 | world-glowing-obfuscated-conservative | [1](v26-2/world-glowing-obfuscated-conservative/screenshots/frame-1.png), [2](v26-2/world-glowing-obfuscated-conservative/screenshots/frame-2.png), [3](v26-2/world-glowing-obfuscated-conservative/screenshots/frame-3.png) | 2 / 3 | 3 / 3 | — | 337 | 0 | — | — |
| 26.2 | world-glowing-original | [1](v26-2/world-glowing-original/screenshots/frame-1.png), [2](v26-2/world-glowing-original/screenshots/frame-2.png), [3](v26-2/world-glowing-original/screenshots/frame-3.png) | — | — | — | 0 | — | — | 4 |
| 26.2 | world-glowing-trace | [1](v26-2/world-glowing-trace/screenshots/frame-1.png), [2](v26-2/world-glowing-trace/screenshots/frame-2.png), [3](v26-2/world-glowing-trace/screenshots/frame-3.png) | 2 / 3 | — | — | 300 | 0 | — | — |
| 26.3 | world-glowing-minified | [1](v26-3/world-glowing-minified/screenshots/frame-1.png), [2](v26-3/world-glowing-minified/screenshots/frame-2.png), [3](v26-3/world-glowing-minified/screenshots/frame-3.png) | 3 / 3 | — | — | 312 | 0 | — | — |
| 26.3 | world-glowing-minified-typed | [1](v26-3/world-glowing-minified-typed/screenshots/frame-1.png), [2](v26-3/world-glowing-minified-typed/screenshots/frame-2.png), [3](v26-3/world-glowing-minified-typed/screenshots/frame-3.png) | 2 / 3 | — | 2 / 3 | 0 | 0 | 0 | — |
| 26.3 | world-glowing-obfuscated-aggressive | [1](v26-3/world-glowing-obfuscated-aggressive/screenshots/frame-1.png), [2](v26-3/world-glowing-obfuscated-aggressive/screenshots/frame-2.png), [3](v26-3/world-glowing-obfuscated-aggressive/screenshots/frame-3.png) | 3 / 3 | 3 / 3 | — | 312 | 0 | — | — |
| 26.3 | world-glowing-obfuscated-aggressive-r3 | [1](v26-3/world-glowing-obfuscated-aggressive-r3/screenshots/frame-1.png), [2](v26-3/world-glowing-obfuscated-aggressive-r3/screenshots/frame-2.png), [3](v26-3/world-glowing-obfuscated-aggressive-r3/screenshots/frame-3.png) | 2 / 3 | 2 / 3 | 1 / 3 | 0 | 0 | 0 | — |
| 26.3 | world-glowing-obfuscated-aggressive-typed | [1](v26-3/world-glowing-obfuscated-aggressive-typed/screenshots/frame-1.png), [2](v26-3/world-glowing-obfuscated-aggressive-typed/screenshots/frame-2.png), [3](v26-3/world-glowing-obfuscated-aggressive-typed/screenshots/frame-3.png) | 2 / 3 | 2 / 3 | 2 / 3 | 312 | 0 | 0 | — |
| 26.3 | world-glowing-obfuscated-balanced | [1](v26-3/world-glowing-obfuscated-balanced/screenshots/frame-1.png), [2](v26-3/world-glowing-obfuscated-balanced/screenshots/frame-2.png), [3](v26-3/world-glowing-obfuscated-balanced/screenshots/frame-3.png) | 2 / 3 | 2 / 3 | — | 312 | 0 | — | — |
| 26.3 | world-glowing-obfuscated-balanced-r3 | [1](v26-3/world-glowing-obfuscated-balanced-r3/screenshots/frame-1.png), [2](v26-3/world-glowing-obfuscated-balanced-r3/screenshots/frame-2.png), [3](v26-3/world-glowing-obfuscated-balanced-r3/screenshots/frame-3.png) | 3 / 3 | 3 / 3 | 3 / 3 | 312 | 0 | 0 | — |
| 26.3 | world-glowing-obfuscated-balanced-typed | [1](v26-3/world-glowing-obfuscated-balanced-typed/screenshots/frame-1.png), [2](v26-3/world-glowing-obfuscated-balanced-typed/screenshots/frame-2.png), [3](v26-3/world-glowing-obfuscated-balanced-typed/screenshots/frame-3.png) | 3 / 3 | 3 / 3 | 2 / 3 | 312 | 0 | 0 | — |
| 26.3 | world-glowing-obfuscated-conservative | [1](v26-3/world-glowing-obfuscated-conservative/screenshots/frame-1.png), [2](v26-3/world-glowing-obfuscated-conservative/screenshots/frame-2.png), [3](v26-3/world-glowing-obfuscated-conservative/screenshots/frame-3.png) | 2 / 3 | 2 / 3 | — | 312 | 0 | — | — |
| 26.3 | world-glowing-original | [1](v26-3/world-glowing-original/screenshots/frame-1.png), [2](v26-3/world-glowing-original/screenshots/frame-2.png), [3](v26-3/world-glowing-original/screenshots/frame-3.png) | — | — | — | 312 | — | — | — |

Each screenshot contains 480,000 pixels. A pixel exceeds tolerance if any RGB channel differs by more than 2 levels. The JSON reports exact differences as well. Each scene starts from a fresh fixed-seed save with improved transparency, a fixed camera and a stained-glass transparency test. The glowing scene adds a stationary armor stand and disables the autosave indicator.
Historical glowing scene comparisons against original matched exactly in 45 of 132 frame pairs. The largest channel difference was 3 levels. At most 373 pixels exceeded tolerance in one pair.
Historical glowing scene comparisons against minified matched exactly in 65 of 99 frame pairs. The largest channel difference was 1 level. Every pair stayed within tolerance.
`minified-typed` matched vanilla exactly in 13 of 33 frame pairs. The largest channel difference was 2. At most 0 pixels exceeded tolerance in a pair.
`minified-typed` matched the previous snapshot exactly in 18 of 33 frame pairs. The largest channel difference was 1. At most 0 pixels exceeded tolerance in a pair.
`minified-typed` matched the first frame of the same run exactly in 0 of 22 frame pairs. The largest channel difference was 3. At most 337 pixels exceeded tolerance in a pair.
`obfuscated-aggressive-r3` matched vanilla exactly in 10 of 21 frame pairs. The largest channel difference was 2. At most 0 pixels exceeded tolerance in a pair.
`obfuscated-aggressive-r3` matched the previous snapshot exactly in 14 of 21 frame pairs. The largest channel difference was 1. At most 0 pixels exceeded tolerance in a pair.
`obfuscated-aggressive-r3` matched the first frame of the same run exactly in 0 of 14 frame pairs. The largest channel difference was 3. At most 364 pixels exceeded tolerance in a pair.
`obfuscated-aggressive-typed` matched vanilla exactly in 16 of 33 frame pairs. The largest channel difference was 2. At most 0 pixels exceeded tolerance in a pair.
`obfuscated-aggressive-typed` matched the previous snapshot exactly in 16 of 33 frame pairs. The largest channel difference was 2. At most 0 pixels exceeded tolerance in a pair.
`obfuscated-aggressive-typed` matched the first frame of the same run exactly in 0 of 22 frame pairs. The largest channel difference was 3. At most 312 pixels exceeded tolerance in a pair.
`obfuscated-balanced-r3` matched vanilla exactly in 11 of 24 frame pairs. The largest channel difference was 2. At most 0 pixels exceeded tolerance in a pair.
`obfuscated-balanced-r3` matched the previous snapshot exactly in 15 of 24 frame pairs. The largest channel difference was 1. At most 0 pixels exceeded tolerance in a pair.
`obfuscated-balanced-r3` matched the first frame of the same run exactly in 0 of 16 frame pairs. The largest channel difference was 3. At most 337 pixels exceeded tolerance in a pair.
`obfuscated-balanced-typed` matched vanilla exactly in 17 of 33 frame pairs. The largest channel difference was 2. At most 0 pixels exceeded tolerance in a pair.
`obfuscated-balanced-typed` matched the previous snapshot exactly in 19 of 33 frame pairs. The largest channel difference was 3. At most 303 pixels exceeded tolerance in a pair.
`obfuscated-balanced-typed` matched the first frame of the same run exactly in 0 of 22 frame pairs. The largest channel difference was 4. At most 2750 pixels exceeded tolerance in a pair.

Coverage is bounded to the reported scenarios. Other worlds, full conditional variant coverage, numerical equivalence outside the captured frames and GPU performance require separate checks.
