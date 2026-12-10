# A development shell for Nix users: `nix develop` gives stable Rust (with its sources and rust-analyzer),
# pkg-config, the Nix tools, and on Linux the GTK and tray libraries the app links to.
{
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { nixpkgs, rust-overlay, ... }:
    let
      shellFor = system:
        let
          pkgs = import nixpkgs {
            inherit system;
            overlays = [ (import rust-overlay) ];
            config.allowUnfree = true;
          };
          onLinux = pkgs.stdenv.hostPlatform.isLinux;
          trayLibraries = with pkgs; [ libayatana-appindicator libappindicator ];
          rust = pkgs.rust-bin.stable.latest.default.override {
            extensions = [ "rust-src" "rust-analyzer" ];
          };
        in {
          default = pkgs.mkShell {
            nativeBuildInputs = [ pkgs.pkg-config ] ++ pkgs.lib.optionals onLinux ([ pkgs.gtk3 ] ++ trayLibraries);
            buildInputs = [ rust pkgs.nixd pkgs.alejandra ];
            shellHook = pkgs.lib.optionalString onLinux ''
              export LD_LIBRARY_PATH="${pkgs.lib.makeLibraryPath trayLibraries}:$LD_LIBRARY_PATH"
            '';
          };
        };
    in {
      devShells = nixpkgs.lib.genAttrs nixpkgs.lib.systems.flakeExposed shellFor;
    };
}
