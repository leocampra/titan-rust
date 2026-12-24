//! Compila a `OpenCL::Compute` (C++, no fork do OpenCL-SDK) direto pelo `cc`,
//! sem CMake, e linka o ICD loader do OpenCL do sistema (ADR 0028).
//!
//! - `TITAN_OPENCL_SDK_DIR`: raiz do OpenCL-SDK (padrão: `../OpenCL-SDK`, ao
//!   lado deste repositório). Os submódulos `external/OpenCL-Headers` e
//!   `external/OpenCL-CLHPP` precisam estar inicializados.
//! - `TITAN_OPENCL_LIB_DIR`: diretório extra onde procurar o `libOpenCL`.

use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let sdk = env::var_os("TITAN_OPENCL_SDK_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| manifest.join("../../../OpenCL-SDK"));
    println!("cargo:rerun-if-env-changed=TITAN_OPENCL_SDK_DIR");
    println!("cargo:rerun-if-env-changed=TITAN_OPENCL_LIB_DIR");

    let src_dir = sdk.join("lib/src/Compute");
    let headers = sdk.join("external/OpenCL-Headers");
    let clhpp = sdk.join("external/OpenCL-CLHPP/include");
    for (path, o_que) in [
        (&src_dir, "as fontes da OpenCL::Compute"),
        (&headers.join("CL/cl.h"), "o submódulo OpenCL-Headers"),
        (&clhpp.join("CL/opencl.hpp"), "o submódulo OpenCL-CLHPP"),
    ] {
        if !path.exists() {
            panic!(
                "titan-gpu: não encontrei {o_que} em '{}'. Clone o fork do OpenCL-SDK ao lado \
                 do titan-rust (ou defina TITAN_OPENCL_SDK_DIR) e rode \
                 `git submodule update --init` nele.",
                path.display()
            );
        }
    }

    // O CMake geraria este header com generate_export_header; no build
    // estático ele só precisa de macros vazias.
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    fs::write(
        out.join("OpenCLCompute_Export.h"),
        "#pragma once\n#define COMPUTE_EXPORT\n#define COMPUTE_NO_EXPORT\n",
    )
    .unwrap();

    let mut fontes: Vec<PathBuf> = fs::read_dir(&src_dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "cpp"))
        .collect();
    fontes.sort();
    for entrada in fs::read_dir(&src_dir).unwrap() {
        println!(
            "cargo:rerun-if-changed={}",
            entrada.unwrap().path().display()
        );
    }
    println!(
        "cargo:rerun-if-changed={}",
        sdk.join("lib/include/CL/Compute").display()
    );

    cc::Build::new()
        .cpp(true)
        .std("c++14")
        .files(&fontes)
        .include(sdk.join("lib/include"))
        .include(&headers)
        .include(&clhpp)
        .include(&out)
        .define("CL_HPP_ENABLE_EXCEPTIONS", None)
        .define("OPENCLCOMPUTE_STATIC_DEFINE", None)
        .define("CL_HPP_TARGET_OPENCL_VERSION", "300")
        .define("CL_HPP_MINIMUM_OPENCL_VERSION", "120")
        .define("CL_TARGET_OPENCL_VERSION", "300")
        // Os headers do CLHPP geram avisos que não são nossos.
        .warnings(false)
        .compile("OpenCLCompute");

    linkar_opencl();
    println!("cargo:rustc-link-lib=dylib=pthread");
}

/// Linka o ICD loader. Muitas distribuições instalam só `libOpenCL.so.1` (o
/// runtime) sem o link `libOpenCL.so` do pacote de desenvolvimento; nesse
/// caso o nome exato vai como `+verbatim`.
fn linkar_opencl() {
    let mut dirs: Vec<PathBuf> = env::var_os("TITAN_OPENCL_LIB_DIR")
        .map(|d| vec![PathBuf::from(d)])
        .unwrap_or_default();
    dirs.extend(
        [
            "/usr/lib/x86_64-linux-gnu",
            "/usr/lib64",
            "/usr/lib",
            "/usr/local/lib",
            "/usr/lib/aarch64-linux-gnu",
        ]
        .iter()
        .map(PathBuf::from),
    );
    for dir in &dirs {
        if dir.join("libOpenCL.so").exists() {
            println!("cargo:rustc-link-search=native={}", dir.display());
            println!("cargo:rustc-link-lib=dylib=OpenCL");
            return;
        }
    }
    for dir in &dirs {
        if dir.join("libOpenCL.so.1").exists() {
            println!("cargo:rustc-link-search=native={}", dir.display());
            println!("cargo:rustc-link-lib=dylib:+verbatim=libOpenCL.so.1");
            return;
        }
    }
    if cfg!(target_os = "macos") {
        println!("cargo:rustc-link-lib=framework=OpenCL");
        return;
    }
    panic!(
        "titan-gpu: não encontrei o ICD loader do OpenCL (libOpenCL.so). Instale o pacote \
         `ocl-icd-libopencl1` (ou equivalente) ou defina TITAN_OPENCL_LIB_DIR."
    );
}
