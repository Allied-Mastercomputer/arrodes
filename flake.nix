{
  # Arrodes: `nix develop` gives the toolchain and the libraries of the Linux build, `nix flake check` is the gate:
  # fmt, clippy (pedantic, -D warnings) for Linux, tests, ast-grep rules, taplo and cargo-deny.
  description = "Arrodes: screenshots and screen recording";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    # the RustSec advisory database for `checks.deny` (offline in the sandbox); `nix flake update advisory-db`
    advisory-db = {
      url = "github:rustsec/advisory-db";
      flake = false;
    };
  };

  outputs = { self, nixpkgs, rust-overlay, advisory-db }:
    let
      system = "x86_64-linux";
      pkgs = import nixpkgs { inherit system; overlays = [ rust-overlay.overlays.default ]; };
      toolchain = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;
      # what GPUI links and loads on Linux
      libs = with pkgs; [
        fontconfig
        freetype
        libxkbcommon
        wayland
        vulkan-loader
        libGL
        libx11
        libxcb
        openssl
        zstd
        # recording, sound and finished videos; pipewire brings the source of the screen cast
        gst_all_1.gstreamer
        gst_all_1.gst-plugins-base
        gst_all_1.gst-plugins-good
        gst_all_1.gst-plugins-bad
        gst_all_1.gst-plugins-ugly
        gst_all_1.gst-libav
        pipewire
      ];
    in
    {
      checks.${system} = import ./nix/checks.nix { inherit pkgs advisory-db toolchain libs; name = "arrodes"; };

      devShells.${system}.default = pkgs.mkShell {
        # llvm-rc and clang compile the resource file of the Windows type check
        packages = [ toolchain pkgs.pkg-config pkgs.cmake pkgs.cargo-deny pkgs.taplo pkgs.ast-grep pkgs.llvmPackages.llvm pkgs.llvmPackages.clang-unwrapped ];
        buildInputs = libs;
        # the headers of Video4Linux are read by libclang when the camera library is built
        nativeBuildInputs = [ pkgs.rustPlatform.bindgenHook ];
        LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath libs;
        GST_PLUGIN_SYSTEM_PATH_1_0 = pkgs.lib.makeSearchPathOutput "lib" "lib/gstreamer-1.0"
          (with pkgs.gst_all_1; [ gstreamer gst-plugins-base gst-plugins-good gst-plugins-bad gst-plugins-ugly gst-libav ] ++ [ pkgs.pipewire ]);
      };
    };
}
