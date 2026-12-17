{
  lib,
  stdenv,
  rustPlatform,
  pkg-config,
  aws-lc,
  versionCheckHook,
  libGL,
  libxkbcommon,
  vulkan-loader,
  wayland,
  libx11,
  libxcursor,
  libxi,
  libxcb,
}:

let
  # The window libraries are opened at runtime (dlopen) by winit, wgpu and
  # xkbcommon-dl, so nothing links them; they go on the program's runpath.
  runtimeLibs = [
    libGL
    libxkbcommon
    vulkan-loader
    wayland
    libx11
    libxcursor
    libxi
    libxcb
  ];
in
rustPlatform.buildRustPackage (finalAttrs: {
  pname = "rustyard";
  version = (lib.importTOML ../Cargo.toml).workspace.package.version;

  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../Cargo.toml
      ../Cargo.lock
      ../crates
      # Built into the program (include_str!).
      ../registry/index.json
      # Built into the rustyard-site tool, which `cargo test` compiles.
      ../site
      ../packaging/linux
    ];
  };

  cargoLock.lockFile = ../Cargo.lock;

  # Only the app; the workspace's other programs are CI tools.
  cargoBuildFlags = [
    "--package"
    "rustyard"
  ];
  cargoTestFlags = [
    "--package"
    "rustyard"
  ];

  nativeBuildInputs = [ pkg-config ];
  # rustls uses aws-lc, and nixpkgs builds it against the system copy.
  buildInputs = [ aws-lc ];

  postInstall = lib.optionalString stdenv.hostPlatform.isLinux ''
    install -Dm644 packaging/linux/io.github.rustyardorg.rustyard.desktop \
      -t $out/share/applications
    install -Dm644 crates/rustyard/assets/logo-256.png \
      $out/share/icons/hicolor/256x256/apps/io.github.rustyardorg.rustyard.png
    install -Dm644 crates/rustyard/assets/logo-64.png \
      $out/share/icons/hicolor/64x64/apps/io.github.rustyardorg.rustyard.png
  '';

  # After the fixup phase, whose runpath shrinking would drop these again.
  # A runpath rather than a LD_LIBRARY_PATH wrapper: Rustyard starts other
  # programs, and they would all inherit the variable.
  postFixup = lib.optionalString stdenv.hostPlatform.isLinux ''
    patchelf --add-rpath ${lib.makeLibraryPath runtimeLibs} $out/bin/rustyard
  '';

  # `rustyard --version` answers before any window opens.
  nativeInstallCheckInputs = [ versionCheckHook ];
  doInstallCheck = true;

  passthru = { inherit runtimeLibs; };

  meta = {
    description = "App store for applications written in Rust";
    longDescription = ''
      Rustyard finds Rust alternatives to the programs you use, and installs,
      updates and removes them. One native program with a window and a
      command line. A copy installed with Nix leaves updating itself to Nix.
    '';
    homepage = "https://rustyard.store";
    changelog = "https://github.com/rustyardorg/rustyard/releases/tag/v${finalAttrs.version}";
    license = lib.licenses.mit;
    mainProgram = "rustyard";
    platforms = lib.platforms.linux ++ lib.platforms.darwin;
  };
})
