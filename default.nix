{
  lib,
  stdenv,
  cargo,
  rustc,
  lld,
  binaryen,
  wasm-tools,
  wasmtime,
  nodejs,
  python3,
  readability-cli,
  curl,
  writeShellApplication,
}:

let
  manifest = builtins.fromTOML (builtins.readFile ./Cargo.toml);

  src = lib.fileset.toSource {
    root = ./.;
    fileset = lib.fileset.unions [
      ./Cargo.toml
      ./Cargo.lock
      ./src
      ./tests
      ./js
      ./wit
    ];
  };

  wasm = stdenv.mkDerivation {
    pname = "${manifest.package.name}-wasm";
    version = manifest.package.version;
    inherit src;

    nativeBuildInputs = [
      cargo
      rustc
      lld
      binaryen
      wasm-tools
    ];

    nativeCheckInputs = [
      nodejs
      wasmtime
      python3
    ];

    doCheck = true;

    buildPhase = ''
      runHook preBuild
      export HOME="$TMPDIR"
      cargo build --offline --release --lib --target wasm32-unknown-unknown
      wasm-opt -Oz --enable-bulk-memory --enable-nontrapping-float-to-int --enable-sign-ext \
        target/wasm32-unknown-unknown/release/warkdown.wasm \
        -o warkdown.wasm
      wasm-tools component embed --world warkdown wit/ warkdown.wasm -o warkdown.embedded.wasm
      wasm-tools component new warkdown.embedded.wasm -o warkdown.component.wasm
      runHook postBuild
    '';

    checkPhase = ''
      runHook preCheck
      WARKDOWN_WASM="$PWD/warkdown.wasm" node js/test_wasm.mjs
      bash tests/test_wit_component.sh "$PWD/warkdown.component.wasm"
      runHook postCheck
    '';

    installPhase = ''
      runHook preInstall
      mkdir -p "$out/wit"
      install -Dm444 warkdown.wasm "$out/warkdown.wasm"
      install -Dm444 warkdown.component.wasm "$out/warkdown.component.wasm"
      install -Dm444 js/warkdown.mjs "$out/warkdown.mjs"
      install -Dm444 js/warkdown.d.mts "$out/warkdown.d.mts"
      install -Dm444 js/warkdown.worker.mjs "$out/warkdown.worker.mjs"
      install -Dm444 js/warkdown.worker.d.mts "$out/warkdown.worker.d.mts"
      install -Dm444 js/package.json "$out/package.json"
      install -Dm444 wit/warkdown.wit "$out/wit/warkdown.wit"
      runHook postInstall
    '';

    meta = {
      description = "Zero-dependency HTML -> Readability -> Markdown core WASM + WIT Component module";
      license = lib.licenses.mit;
    };
  };

  siteSrc = lib.fileset.toSource {
    root = ./site;
    fileset = ./site;
  };

  site = stdenv.mkDerivation {
    pname = "${manifest.package.name}-site";
    version = manifest.package.version;
    src = siteSrc;

    dontBuild = true;

    installPhase = ''
      runHook preInstall
      mkdir -p "$out/wit"
      install -Dm444 index.html "$out/index.html"
      install -Dm444 style.css "$out/style.css"
      install -Dm444 app.js "$out/app.js"
      install -Dm444 "${wasm}/warkdown.wasm" "$out/warkdown.wasm"
      install -Dm444 "${wasm}/warkdown.component.wasm" "$out/warkdown.component.wasm"
      install -Dm444 "${wasm}/warkdown.mjs" "$out/warkdown.mjs"
      install -Dm444 "${wasm}/warkdown.d.mts" "$out/warkdown.d.mts"
      install -Dm444 "${wasm}/warkdown.worker.mjs" "$out/warkdown.worker.mjs"
      install -Dm444 "${wasm}/warkdown.worker.d.mts" "$out/warkdown.worker.d.mts"
      install -Dm444 "${wasm}/wit/warkdown.wit" "$out/wit/warkdown.wit"
      runHook postInstall
    '';

    meta = {
      description = "Static interactive WebAssembly showcase page for warkdown";
      license = lib.licenses.mit;
    };
  };

  harnessPython = python3.withPackages (ps: [
    ps.beautifulsoup4
    ps.markdownify
  ]);

  harnessSrc = lib.fileset.toSource {
    root = ./.;
    fileset = lib.fileset.unions [
      ./harness
      ./js/warkdown.mjs
    ];
  };

  native = stdenv.mkDerivation {
    pname = manifest.package.name;
    version = manifest.package.version;
    inherit src;

    nativeBuildInputs = [
      cargo
      rustc
    ];

    doCheck = true;

    buildPhase = ''
      runHook preBuild
      export HOME="$TMPDIR"
      cargo build --offline --release --bin warkdown
      runHook postBuild
    '';

    checkPhase = ''
      runHook preCheck
      export HOME="$TMPDIR"
      cargo test --offline
      runHook postCheck
    '';

    installPhase = ''
      runHook preInstall
      install -Dm755 target/release/warkdown "$out/bin/warkdown"
      ln -s warkdown "$out/bin/page-markdown"
      ln -s warkdown "$out/bin/readable"
      runHook postInstall
    '';

    passthru = {
      inherit wasm harness site;
    };

    meta = {
      description = "Zero-dependency single-binary HTML parser, Readability extractor, and Markdown converter";
      license = lib.licenses.mit;
      mainProgram = "warkdown";
    };
  };

  harness = writeShellApplication {
    name = "warkdown-harness";
    runtimeInputs = [
      harnessPython
      readability-cli
      nodejs
      curl
    ];
    text = ''
      export WARKDOWN_BIN="${native}/bin/warkdown"
      export WARKDOWN_WASM="${wasm}/warkdown.wasm"
      export READABLE_BIN="${readability-cli}/bin/readable"
      export NODE_BIN="${nodejs}/bin/node"
      exec ${harnessPython}/bin/python3 "${harnessSrc}/harness/compare.py" "$@"
    '';
  };
in
native
