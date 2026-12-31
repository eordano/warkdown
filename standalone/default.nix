{
  lib,
  rustPlatform,
  craneLib ? null,
}:

let
  manifest = builtins.fromTOML (builtins.readFile ./Cargo.toml);

  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../Cargo.toml
      ../Cargo.lock
      ../src
      ./Cargo.toml
      ./Cargo.lock
      ./src
      ./tests
    ];
  };

  postInstall = ''
    ln -s warkdown-standalone "$out/bin/warkdown"
    ln -s warkdown-standalone "$out/bin/page-markdown"
    ln -s warkdown-standalone "$out/bin/readable"
  '';

  meta = {
    description = "Self-contained single-binary warkdown with built-in HTTP/1.1, rustls TLS, SOCKS5h, and gzip (zero external binaries)";
    license = lib.licenses.mit;
    mainProgram = "warkdown-standalone";
  };
in
if craneLib == null then
  rustPlatform.buildRustPackage {
    pname = manifest.package.name;
    version = manifest.package.version;
    inherit src postInstall meta;

    sourceRoot = "${src.name}/standalone";

    cargoLock.lockFile = ./Cargo.lock;
  }
else
  let
    commonArgs = {
      pname = manifest.package.name;
      version = manifest.package.version;
      cargoToml = ./Cargo.toml;
      cargoLock = ./Cargo.lock;
      strictDeps = true;
      postUnpack = ''sourceRoot="$sourceRoot/standalone"'';
    };
    dummySrc = craneLib.mkDummySrc {
      inherit src;
      cargoLock = ./Cargo.lock;
    };
    cargoArtifacts = craneLib.buildDepsOnly (
      commonArgs
      // {
        inherit dummySrc;
      }
    );
  in
  craneLib.buildPackage (
    commonArgs
    // {
      inherit
        src
        cargoArtifacts
        postInstall
        meta
        ;
    }
  )
