{
  lib,
  rustPlatform,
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
in
rustPlatform.buildRustPackage {
  pname = manifest.package.name;
  version = manifest.package.version;
  inherit src;

  sourceRoot = "${src.name}/standalone";

  cargoLock.lockFile = ./Cargo.lock;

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
}
