#!/usr/bin/env python3
"""Where the wasm size of the gallery comes from.

    scripts/wasm-size.py

Builds the gallery (with the features its Cargo.toml asks for) with the `web` profile, runs wasm-bindgen and wasm-opt -Oz the way trunk does
but keeps the function names, and adds up the size of the functions per component with `twiggy`
(`cargo install twiggy`; trunk's cached wasm-bindgen and wasm-opt are used). Function sizes are
what is left after inlining, so a function that LTO pulled into its caller counts for the caller.
Data segments (about a fifth of the file) can't be attributed to crates and are printed as a total.
"""
import collections, csv, glob, os, re, subprocess, sys, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

# crates by component; a crate that isn't listed lands in "other crates"
G={
 'own: deltaui + gallery + reactive':['deltaui','gallery','deltaui_reactive','deltaui_macros'],
 'toolkit deps (ui-events, accesskit, imaging, masonry re-exports)':['masonry','masonry_core','ui_events','ui_events_web','accesskit','tree_arena','understory_virtual_list','imaging','vello_api'],
 'text: parley/fontique/shaping/fonts':['parley','fontique','harfrust','rustybuzz','skrifa','read_fonts','ttf_parser','font_types','icu_segmenter','icu_properties','icu_collections','swash','unicode_bidi','zeno','hashbrown_text'],
 'GPU: naga':['naga'],
 'GPU: wgpu/wgpu_core/wgpu_hal/hybrid':['wgpu','wgpu_core','wgpu_hal','wgpu_types','vello_hybrid','imaging_vello_hybrid','imaging_wgpu','web_sys','js_sys','wasm_bindgen'],
 'CPU rasterizer: vello_cpu/common/simd/kurbo':['vello_cpu','vello_common','fearless_simd','kurbo','peniko','imaging_vello_cpu','color','linebender_resource_handle'],
 'SVG: usvg/resvg/tiny-skia/xml':['usvg','resvg','tiny_skia','tiny_skia_path','roxmltree','svgtypes','simplecss','strict_num','fontdb','data_url','imagesize','xmlwriter','base64','kurbo_svg','siphasher','unicode_script','unicode_vo'],
 'image codecs: png/jpeg/webp/gif':['png','zune_jpeg','zune_core','image_webp','image','fdeflate','miniz_oxide','weezl','gif','crc32fast','adler2','flate2','bytemuck_img'],
 'markdown (pulldown_cmark)':['pulldown_cmark','unicase'],
 'std/core/alloc/hashbrown/dlmalloc':['core','alloc','std','hashbrown','compiler_builtins','dlmalloc','smallvec','__rustc','hashbrown','slotmap','indexmap','bytemuck','memchr','log','tracing','tracing_core','libm','panic_unwind','unwind'],
}
rev = {c: g for g, cs in G.items() for c in cs}

def tool(pattern):
    found = sorted(glob.glob(os.path.expanduser(pattern)))
    if not found:
        sys.exit(f"{pattern} not found: run `trunk build` once so it caches the tool")
    return found[-1]

def main():
    out = tempfile.mkdtemp(prefix="wasm-size-")
    subprocess.run(["cargo", "build", "--profile", "web", "-p", "gallery", "--bin", "gallery",
                    "--target", "wasm32-unknown-unknown"], cwd=ROOT, check=True)
    lock = open(f"{ROOT}/Cargo.lock").read()
    version = re.search(r'name = "wasm-bindgen"\nversion = "([^"]+)"', lock).group(1)
    subprocess.run([tool(f"~/.cache/trunk/wasm-bindgen-{version}/wasm-bindgen"), "--target", "web", "--keep-debug",
                    "--no-demangle", "--out-dir", out,
                    f"{ROOT}/target/wasm32-unknown-unknown/web/gallery.wasm"], check=True)
    wasm = f"{out}/opt.wasm"
    subprocess.run([tool("~/.cache/trunk/wasm-opt-*/bin/wasm-opt"), "-Oz", "-g", "--all-features",
                    f"{out}/gallery_bg.wasm", "-o", wasm], check=True)
    rows = subprocess.run(["twiggy", "top", "-n", "1000000", "--format", "csv", wasm],
                          check=True, capture_output=True, text=True).stdout
    names = ("function names", "data names", "custom", "data segment", "elem", "type", "import",
             "export", "memory", "global", "table", "module")
    code = collections.Counter(); other = collections.Counter(); modules = collections.Counter(); data = names_size = 0
    for r in csv.DictReader(rows.splitlines()):
        nm = r["Name"].strip('"'); size = int(r["ShallowSize"])
        if nm.startswith("data segment"): data += size; continue
        if nm.startswith(("function names", "data names")): names_size += size; continue
        if nm.startswith(names) or not re.match(r"^(code\[|[<_A-Za-z])", nm): continue
        if nm.startswith("code["): code["(unnamed functions)"] += size; continue
        m = re.match(r"^<*(?:&|\*const |\*mut |mut |dyn |\()*([A-Za-z0-9_]+)(?:\[[0-9a-f]+\])?(::([A-Za-z0-9_]+))?", nm)
        crate = m.group(1) if m else "misc"
        group = rev.get(crate)
        if group is None: other[crate] += size; group = "other crates"
        code[group] += size
        if crate == "deltaui": modules[m.group(3)] += size
    total = sum(code.values())
    shipped = os.path.getsize(wasm) - names_size
    print(f"\nwasm without the name section: {shipped:,} bytes; functions {total:,}, data segments {data:,}")
    for k, v in code.most_common(): print(f"{v:>10,} {v / total * 100:5.1f}%  {k}")
    print("\nlargest deltaui modules:", ", ".join(f"{k} {v // 1024} KB" for k, v in modules.most_common(8)))
    print("largest uncategorized crates:", ", ".join(f"{k} {v // 1024} KB" for k, v in other.most_common(6)))

main()
