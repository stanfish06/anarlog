{
  description = "Anarlog development shell";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";

  outputs =
    { nixpkgs, ... }:
    let
      systems = [
        "aarch64-darwin"
        "x86_64-darwin"
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});
    in
    {
      # `nix run` (macOS): build the desktop app, install it into /Applications, and install its CLI
      apps = nixpkgs.lib.genAttrs [ "aarch64-darwin" "x86_64-darwin" ] (
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
          install-desktop = pkgs.writeShellApplication {
            name = "install-desktop";
            # Xcode's cc, codesign, and ditto come from the inherited PATH
            runtimeInputs = with pkgs; [
              rustup
              python3
              git
            ];
            text = builtins.readFile ./scripts/install-desktop.sh;
          };
          app = {
            type = "app";
            program = "${install-desktop}/bin/install-desktop";
          };
        in
        {
          default = app;
          install-desktop = app;
        }
      );

      devShells = forAllSystems (
        pkgs:
        let
          inherit (pkgs) lib stdenv;

          common = with pkgs; [
            nodejs_22
            # pnpm shim that installs the version in package.json#packageManager
            corepack_22
            # rustup honors rust-toolchain.toml per directory; root and apps/desktop-gpui pin different channels
            rustup
            process-compose
            go-task
            cmake
            ninja
            pkg-config
            python3
          ];

          # Mirrors scripts/setup-linux-others.sh
          linuxLibs = with pkgs; [
            openssl
            alsa-lib
            udev
            libpulseaudio
            pipewire
            fontconfig
            freetype
            libxkbcommon
            wayland
            libx11
            libxcb
            gtk3
            libayatana-appindicator
            xdotool
            vulkan-loader
          ];
        in
        {
          # macOS: no Nix compiler or SDK, so cc, swift-rs, and the Metal shader build use Xcode via xcrun
          default =
            if stdenv.hostPlatform.isDarwin then
              pkgs.mkShellNoCC {
                packages = common;
                COREPACK_ENABLE_DOWNLOAD_PROMPT = "0";
                # Same lookup as crates/transcribe-soniqo/build.rs, which panics without a Metal compiler
                shellHook = lib.optionalString stdenv.hostPlatform.isAarch64 ''
                  if ! xcrun --find metal >/dev/null 2>&1 && [ ! -d /Applications/Xcode.app ] && [ ! -d /Applications/Xcode-beta.app ]; then
                    echo "warning: no Xcode found; the desktop build needs Xcode with its Metal Toolchain (see CONTRIBUTING.md)" >&2
                  fi
                '';
              }
            else
              pkgs.mkShell {
                packages = common ++ [ pkgs.clang ];
                buildInputs = linuxLibs;
                COREPACK_ENABLE_DOWNLOAD_PROMPT = "0";
                LIBCLANG_PATH = "${pkgs.llvmPackages.libclang.lib}/lib";
                # GPUI dlopens Wayland, X11, xkbcommon, and Vulkan at runtime
                LD_LIBRARY_PATH = lib.makeLibraryPath linuxLibs;
              };
        }
      );
    };
}
