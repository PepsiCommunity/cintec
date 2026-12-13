{
  lib,
  stdenv,
  stdenvNoCC,
  fetchurl,
  patchelf,
  makeWrapper,
  mpv,
  ffmpeg,
  dependencies,
}:
let
  release = lib.importJSON ./release.json;
  target = stdenv.hostPlatform.config;
  archive = "cintec-${release.version}-${target}.tar.gz";
  runtimeLibraries = lib.makeLibraryPath (dependencies.runtimeLibraries ++ [ stdenv.cc.cc.lib ]);
in
stdenvNoCC.mkDerivation {
  pname = "cintec";
  inherit (release) version;

  src = fetchurl {
    url = "https://github.com/PepsiCommunity/cintec/releases/download/v${release.version}/${archive}";
    hash = release.hashes.${target} or (throw "Cintec has no release archive for ${target}");
  };

  nativeBuildInputs = [ patchelf makeWrapper ];
  dontConfigure = true;
  dontBuild = true;
  dontPatchELF = true;
  dontStrip = true;
  strictDeps = true;

  installPhase = ''
    runHook preInstall

    install -Dm755 cintec "$out/bin/cintec"
    patchelf --set-interpreter "${stdenv.cc.bintools.dynamicLinker}" \
      --set-rpath "${runtimeLibraries}" "$out/bin/cintec"

    install -Dm644 cintec.desktop "$out/share/applications/cintec.desktop"
    substituteInPlace "$out/share/applications/cintec.desktop" \
      --replace-fail 'Exec=cintec' "Exec=$out/bin/cintec"

    install -Dm644 README.md "$out/share/doc/cintec/README.md"
    install -Dm644 config.example.toml "$out/share/doc/cintec/config.example.toml"

    wrapProgram "$out/bin/cintec" \
      --prefix PATH : ${lib.makeBinPath [ mpv ffmpeg ]} \
      --prefix LD_LIBRARY_PATH : ${runtimeLibraries}

    runHook postInstall
  '';

  doInstallCheck = stdenv.buildPlatform.canExecute stdenv.hostPlatform;
  installCheckPhase = ''
    runHook preInstallCheck
    XDG_CONFIG_HOME="$TMPDIR" "$out/bin/cintec" --help > /dev/null
    runHook postInstallCheck
  '';

  meta = {
    description = "Keyboard-first directory music player";
    license = lib.licenses.gpl3Plus;
    sourceProvenance = [ lib.sourceTypes.binaryNativeCode ];
    platforms = [ "x86_64-linux" "aarch64-linux" ];
    mainProgram = "cintec";
  };
}
