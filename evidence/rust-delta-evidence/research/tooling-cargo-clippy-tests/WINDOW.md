# tooling-cargo-clippy-tests — ventana 1.81 → 1.100

Cargo, clippy, rustfmt, rustdoc y el harness de tests. Complementa
`research/tooling-cargo-clippy-msrv/` (que añade MSRV y perfiles).

### `cargo info` (1.82)
- versión: 1.82 | estado: estable | edición: no aplica
- fuente: https://github.com/rust-lang/cargo/pull/14141
- qué cambia: subcomando para inspeccionar metadatos de un crate del registro sin añadirlo.
- ejemplo mínimo:
  ```bash
  cargo info webfang
  ```
- categoría: tooling
- relevancia para un crawler/scraper async: baja
- confianza: alta

### `CARGO_MANIFEST_PATH` y `package.autolib` (1.83)
- versión: 1.83 | estado: estable | edición: no aplica
- fuente: https://github.com/rust-lang/cargo/pull/14404 · https://github.com/rust-lang/cargo/pull/14591
- qué cambia: el build script recibe la ruta exacta del manifiesto, y `autolib = false` permite
  desactivar la autodetección de `[lib]`.
- ejemplo mínimo:
  ```toml
  [package]
  autolib = false
  ```
- categoría: tooling
- relevancia para un crawler/scraper async: baja
- confianza: alta

### `CARGO_CFG_FEATURE` en build scripts (1.85)
- versión: 1.85 | estado: estable | edición: no aplica
- fuente: https://github.com/rust-lang/cargo/pull/14902
- qué cambia: las features activas llegan como variable, sin parsear `--cfg feature=...`.
- ejemplo mínimo:
  ```rust
  let feats = std::env::var("CARGO_CFG_FEATURE").unwrap_or_default();
  ```
- categoría: tooling
- relevancia para un crawler/scraper async: media — el crate tiene features (`chromium`,
  `console`) y un build script mínimo.
- confianza: alta

### `--exclude-lockfile` (1.87)
- versión: 1.87 | estado: estable | edición: no aplica
- fuente: https://github.com/rust-lang/cargo/pull/15234
- qué cambia: `cargo package` puede excluir el `Cargo.lock` del paquete.
- ejemplo mínimo:
  ```bash
  cargo package --exclude-lockfile
  ```
- categoría: tooling
- relevancia para un crawler/scraper async: baja
- confianza: alta

### Recolección de basura automática y `--no-capture` (1.88)
- versión: 1.88 | estado: estable | edición: no aplica
- fuente: https://github.com/rust-lang/cargo/pull/14287 · https://github.com/rust-lang/rust/pull/139224
- qué cambia: Cargo hace GC de artefactos viejos, y libtest acepta `--no-capture` (el viejo
  `--nocapture` queda deprecado).
- ejemplo mínimo:
  ```bash
  cargo test -- --no-capture
  ```
- categoría: tooling
- relevancia para un crawler/scraper async: media — los scripts de test del repo podrían seguir
  usando `--nocapture`; el nuevo nombre es el consistente.
- confianza: alta

### Doctests: `ignore-*` por target y `--test-runtool` (1.88)
- versión: 1.88 | estado: estable | edición: no aplica
- fuente: https://github.com/rust-lang/rust/pull/137096
- qué cambia: un doctest puede ignorarse según el target (`ignore-windows`) y se puede fijar un
  runner para ejecutarlo en cross-compilación.
- ejemplo mínimo:
  ````rust
  /// ```ignore-windows
  /// std::fs::symlink_metadata("x").ok();
  /// ```
  ````
- categoría: tooling
- relevancia para un crawler/scraper async: media — el proyecto compila para Windows y Linux y
  tiene doctests de plataforma.
- confianza: alta

### `cargo fix` con la misma selección de targets (1.89)
- versión: 1.89 | estado: estable (cambio de comportamiento) | edición: no aplica
- fuente: https://github.com/rust-lang/cargo/pull/15192
- qué cambia: `cargo fix`/`cargo clippy --fix` ya no aplican a todos los targets por defecto;
  usan la selección normal de build salvo `--edition`.
- ejemplo mínimo:
  ```bash
  cargo clippy --fix --all-targets
  ```
- categoría: tooling
- relevancia para un crawler/scraper async: media — un `fix` que antes tocaba tests/benches
  ahora solo toca el target por defecto.
- confianza: alta

### `lld` por defecto en `x86_64-unknown-linux-gnu` (1.90)
- versión: 1.90 | estado: estable | edición: no aplica
- fuente: https://github.com/rust-lang/rust/pull/140525 · https://blog.rust-lang.org/2025/09/01/rust-lld-on-1.90.0-stable/
- qué cambia: el linker por defecto pasa a `rust-lld` en ese target, con enlaces más rápidos.
- ejemplo mínimo:
  ```bash
  cargo build --release   # usa rust-lld salvo -Clinker configurado
  ```
- categoría: perf
- relevancia para un crawler/scraper async: alta — tiempos de link en CI y en cada worktree.
- confianza: alta

### `build.build-dir` y `host-tuple` (1.91)
- versión: 1.91 | estado: estable | edición: no aplica
- fuente: https://github.com/rust-lang/cargo/pull/15833 · https://github.com/rust-lang/cargo/pull/15838
- qué cambia: directorio de artefactos intermedios configurable y `--target host-tuple` para
  referirse al host sin conocer el triple.
- ejemplo mínimo:
  ```bash
  cargo build --target host-tuple
  ```
- categoría: tooling
- relevancia para un crawler/scraper async: media — caché mbx y worktrees con target propio.
- confianza: alta

### `CARGO_CFG_DEBUG_ASSERTIONS` y `cargo clean --workspace` (1.93)
- versión: 1.93 | estado: estable | edición: no aplica
- fuente: https://github.com/rust-lang/cargo/pull/16160 · https://github.com/rust-lang/cargo/pull/16263
- qué cambia: el build script conoce si el perfil tiene debug assertions, y `cargo clean` acepta
  `--workspace`.
- ejemplo mínimo:
  ```bash
  cargo clean --workspace
  ```
- categoría: tooling
- relevancia para un crawler/scraper async: media — limpieza de un workspace de 6 crates.
- confianza: alta

### `include` de config, TOML 1.1 y `CARGO_BIN_EXE_<crate>` en runtime (1.94)
- versión: 1.94 | estado: estable | edición: no aplica
- fuente: https://github.com/rust-lang/cargo/pull/16415 · https://github.com/rust-lang/cargo/pull/16421
- qué cambia: la config de Cargo puede incluir otros archivos, se parsea TOML 1.1, y
  `CARGO_BIN_EXE_<crate>` está disponible también en runtime (no solo en compilación de tests).
- ejemplo mínimo:
  ```toml
  # .cargo/config.toml
  include = [".cargo/ci.toml"]
  ```
- categoría: tooling
- relevancia para un crawler/scraper async: media — la regla del harness (`webfang_path()`) sigue
  siendo necesaria en el workspace virtual, pero el binario ya se localiza en runtime.
- confianza: media

### CVEs de Cargo corregidos (1.96)
- versión: 1.96 | estado: estable (seguridad) | edición: no aplica
- fuente: https://blog.rust-lang.org/2026/05/25/cve-2026-5222/ · https://blog.rust-lang.org/2026/05/25/cve-2026-5223/
- qué cambia: se corrigen CVE-2026-5222 y CVE-2026-5223 en Cargo; el toolchain 1.100 ya las
  incluye.
- ejemplo mínimo:
  ```bash
  rustc -V   # 1.100.0: CVEs corregidas en la cadena de Cargo
  ```
- categoría: seguridad
- relevancia para un crawler/scraper async: media — solo relevante si un runner fija un
  toolchain anterior para publicar o instalar.
- confianza: media

### `build.warnings` y `resolver.lockfile-path` (1.97)
- versión: 1.97 | estado: estable | edición: no aplica
- fuente: https://github.com/rust-lang/cargo/pull/16796 · https://github.com/rust-lang/cargo/pull/16694
- qué cambia: política de warnings en config (en vez de `-D warnings` por invocación) y ruta
  explícita del lockfile.
- ejemplo mínimo:
  ```toml
  [build]
  warnings = "deny"
  ```
- categoría: tooling
- relevancia para un crawler/scraper async: alta — el CI repite `-D warnings` en cada job.
- confianza: alta

### rustfmt descubre módulos de `cfg_select!` (1.98)
- versión: 1.98 | estado: estable | edición: no aplica
- fuente: https://github.com/rust-lang/rust/pull/158372
- qué cambia: rustfmt formatea también los módulos declarados dentro de `cfg_select!`; puede
  aparecer más código formateado de golpe.
- ejemplo mínimo:
  ```rust
  cfg_select! { unix => { mod imp; }, windows => { mod imp; } }
  ```
- categoría: tooling
- relevancia: baja
- confianza: media

### Perfil `debug`, CI sin incremental y `default-features` por miembro (1.99)
- versión: 1.99 | estado: estable | edición: 2024 (solo la última)
- fuente: https://github.com/rust-lang/cargo/pull/17220 · https://doc.rust-lang.org/stable/cargo/reference/profiles.html#debug
- qué cambia: nuevo perfil `debug`, Cargo desactiva incremental cuando detecta `CI`, y un
  miembro en edición 2024 puede desactivar `default-features` heredadas.
- ejemplo mínimo:
  ```bash
  CI=true cargo build --workspace
  ```
- categoría: perf
- relevancia para un crawler/scraper async: media — el repo ya fija `CARGO_INCREMENTAL=0`.
- confianza: alta

### Lints de Cargo, cooldown y layout de `build-dir` (1.100)
- versión: 1.100 | estado: estable | edición: no aplica
- fuente: https://doc.rust-lang.org/stable/cargo/reference/lints.html · https://doc.rust-lang.org/stable/cargo/reference/build-cache.html
- qué cambia: `[lints.cargo]` con `unused_dependencies`, edad mínima de publicación y un layout
  nuevo de artefactos intermedios (usar los mensajes JSON en vez de rutas).
- ejemplo mínimo:
  ```toml
  [lints.cargo]
  unused_dependencies = "warn"
  ```
- categoría: tooling
- relevancia para un crawler/scraper async: alta — workspace con ~90 dependencias directas y
  caché mbx.
- confianza: alta
