"""Prepare the vanilla inventory's legacy desktop GLSL compiler inputs."""
import functools
import posixpath
import re

# Mask comments in-place so matches retain source offsets and physical line counts.
COMMENTS = re.compile(r'//[^\r\n]*|/\*[\s\S]*?\*/')
IMPORT = re.compile(r'(?m)^[^\S\r\n]*#[^\S\r\n]*moj_import[^\S\r\n]*("([^"\r\n]*)"|<([^>\r\n]*)>)')
VERSION = re.compile(r'(?m)^[^\S\r\n]*#[^\S\r\n]*version[^\S\r\n]+(\d+)')
PATH = re.compile(r'[a-z0-9/._-]+')
NAMESPACE = re.compile(r'[a-z0-9_.-]+')


def mask(source):
    return COMMENTS.sub(lambda m: re.sub(r'[^\r\n]', ' ', m[0]), source)


def asset_path(path):
    if not path.startswith("assets/minecraft/shaders/"):
        raise ValueError(f"inventory stage is outside the vanilla namespace: {path}")
    return path.removeprefix("assets/minecraft/")


@functools.lru_cache(maxsize=4096)
def expand(root, stage, version, defines, startup):
    """Implement the legacy corpus import and define injection rules."""
    relative = asset_path(stage)
    root_dir = posixpath.dirname(relative)
    seen = set()
    next_id = 0
    max_version = 0

    def visit(relative, namespace, prefix, source_id, depth):
        nonlocal next_id, max_version
        if depth > 64:
            raise ValueError(f"import depth exceeds 64: {relative}")
        path = root / relative if namespace == "minecraft" else root / "assets" / namespace / relative
        source = path.read_bytes().decode("utf-8")
        clean = mask(source)
        matches = [] if startup else list(IMPORT.finditer(clean))
        if source_id and (version_match := VERSION.search(clean, 0, matches[0].start() if matches else len(clean))):
            source_match_end = version_match.end()
            max_version = max(max_version, int(version_match[1]))
            start = version_match.start()
            replacement = "/*" + source[start:source_match_end] + "*/"
        else:
            start = source_match_end = -1
            replacement = ""

        def chunk(a, b):
            if a <= start < b:
                return source[a:start] + replacement + source[source_match_end:b]
            return source[a:b]

        parts = []
        cursor = 0
        resume = ""
        for match in matches:
            quoted = match[2] is not None
            operand = prefix + (match[2] if quoted else match[3])
            if version == "1.21.1" and relative.startswith("shaders/program/"):
                raise ValueError(f"legacy post shader cannot import: {relative}")
            ns = "minecraft"
            if quoted:
                target = posixpath.normpath(posixpath.join(root_dir, operand))
                child_prefix = posixpath.dirname(operand)
                child_prefix = child_prefix + "/" if child_prefix else ""
            else:
                if ":" in operand and version != "1.21.1":
                    ns, operand = operand.split(":", 1)
                target = "shaders/include/" + operand
                child_prefix = ""
                if version == "1.21.1":
                    target = posixpath.normpath(target)
            if (not NAMESPACE.fullmatch(ns) or not PATH.fullmatch(target)
                    or ".." in target.split("/") or not target.startswith("shaders/")):
                raise ValueError(f"invalid import {operand!r} in {relative}")
            key = (ns, target)
            if key in seen:
                parts.append(resume + chunk(cursor, match.start()) + "/* duplicate import */")
                resume = ""
            else:
                seen.add(key)
                next_id += 1
                child_id = next_id
                child = visit(target, ns, child_prefix, child_id, depth + 1)
                parts.append(chunk(cursor, match.start()))
                parts.append(f"\n#line 0 {child_id}\n{child}")
                if not child.endswith("\n"):
                    parts.append("\n")
                line = len(re.findall(r"\r\n|\r|\n", source[:match.end()])) + 1
                resume = f"#line {line} {source_id}"
            cursor = match.end()
        tail = chunk(cursor, len(source))
        if resume and not tail.startswith(("\r", "\n")):
            resume += "\n"
        parts.append(resume + tail)
        return "".join(parts)

    source = visit(relative, "minecraft", "", 0, 0)
    if max_version and (match := VERSION.search(mask(source))) and int(match[1]) < max_version:
        start, end = match.span(1)
        source = source[:start] + str(max_version) + source[end:]
    if defines and version != "1.21.1":
        offset = source.find("\n") + 1
        block = "".join(f"#define {key}{' ' + value if value is not None else ''}\n" for key, value in defines)
        source = source[:offset] + block + "#line 1 0\n" + source[offset:]
    return source.encode("utf-8")
