fn main() {
    println!("cargo:rerun-if-env-changed=LIBTORCH");
    if cfg!(target_env = "msvc") && std::env::var_os("LIBTORCH").is_some_and(|p| std::path::PathBuf::from(p).join("lib/torch_cuda.lib").exists()) {
        // CUDA's registration is a DLL initializer. Without a reference, MSVC drops the import.
        println!("cargo:rustc-link-arg=/INCLUDE:?warp_size@cuda@at@@YAHXZ");
        println!("cargo:rustc-link-lib=dylib=torch_cuda");
    }
}
