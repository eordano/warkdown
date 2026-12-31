{
  description = "Zero-dependency Rust HTML5 parser, Mozilla Readability extractor, and Markdown converter";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  };

  outputs =
    { self, nixpkgs }:
    let
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "x86_64-darwin"
        "aarch64-darwin"
      ];
      forAllSystems =
        f:
        nixpkgs.lib.genAttrs systems (
          system:
          f {
            inherit system;
            pkgs = import nixpkgs { inherit system; };
          }
        );
    in
    {
      packages = forAllSystems (
        { pkgs, ... }:
        let
          # Work around nixpkgs wasmtime postInstall header-copy failure; warkdown only uses the CLI.
          wasmtime = pkgs.wasmtime.overrideAttrs (old: {
            cargoBuildFlags = [
              "--package"
              "wasmtime-cli"
            ];
            doCheck = false;
            postInstall =
              builtins.replaceStrings
                [
                  "cp -r target/${pkgs.stdenv.hostPlatform.rust.cargoShortTarget}/release/build/wasmtime-c-api-impl-*/out/include $dev/include"
                ]
                [
                  "mkdir -p $dev/include $lib"
                ]
                old.postInstall;
          });
          warkdown = pkgs.callPackage ./. { inherit wasmtime; };
          standalone = pkgs.callPackage ./standalone { };
        in
        {
          default = warkdown;
          inherit warkdown standalone;
          warkdown-standalone = standalone;
          wasm = warkdown.wasm;
          warkdown-wasm = warkdown.wasm;
          wasm-core = warkdown.wasmCore;
          warkdown-wasm-core = warkdown.wasmCore;
          site = warkdown.site;
          warkdown-site = warkdown.site;
          harness = warkdown.harness;
          warkdown-harness = warkdown.harness;
        }
      );

      apps = forAllSystems (
        { system, ... }:
        let
          p = self.packages.${system};
        in
        {
          default = {
            type = "app";
            program = "${p.warkdown}/bin/warkdown";
          };
          warkdown = {
            type = "app";
            program = "${p.warkdown}/bin/warkdown";
          };
          standalone = {
            type = "app";
            program = "${p.standalone}/bin/warkdown-standalone";
          };
          warkdown-standalone = {
            type = "app";
            program = "${p.standalone}/bin/warkdown-standalone";
          };
          harness = {
            type = "app";
            program = "${p.harness}/bin/warkdown-harness";
          };
          warkdown-harness = {
            type = "app";
            program = "${p.harness}/bin/warkdown-harness";
          };
        }
      );

      checks = forAllSystems (
        { system, ... }:
        let
          p = self.packages.${system};
        in
        {
          inherit (p)
            warkdown
            standalone
            wasm
            site
            ;
        }
      );

      devShells = forAllSystems (
        { pkgs, ... }:
        {
          default = pkgs.mkShell {
            packages = [
              pkgs.cargo
              pkgs.rustc
              pkgs.lld
              pkgs.binaryen
              pkgs.wasm-tools
              (pkgs.wasmtime.overrideAttrs (old: {
                cargoBuildFlags = [
                  "--package"
                  "wasmtime-cli"
                ];
                doCheck = false;
                postInstall =
                  builtins.replaceStrings
                    [
                      "cp -r target/${pkgs.stdenv.hostPlatform.rust.cargoShortTarget}/release/build/wasmtime-c-api-impl-*/out/include $dev/include"
                    ]
                    [
                      "mkdir -p $dev/include $lib"
                    ]
                    old.postInstall;
              }))
              pkgs.nodejs_26
            ];
          };
        }
      );
    };
}
