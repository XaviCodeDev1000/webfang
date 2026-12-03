# stdlib-io-red-fs-tiempo — ventana 1.81 → 1.100

I/O, red, sistema de archivos y tiempo. Complementa `research/stdlib-apis/`.

### `fs::exists` (1.81)
- versión: 1.81 | estado: estable | edición: no aplica
- fuente: https://doc.rust-lang.org/stable/std/fs/fn.exists.html
- qué cambia: comprobación de existencia sin abrir el archivo ni distinguir el tipo de error.
- ejemplo mínimo:
  ```rust
  if std::fs::exists(&out_dir)? { /* ... */ }
  ```
- categoría: ergonomía
- relevancia para un crawler/scraper async: media — preflight de rutas de salida.
- confianza: alta

### `BufRead::skip_until` (1.83)
- versión: 1.83 | estado: estable | edición: no aplica
- fuente: https://doc.rust-lang.org/stable/std/io/trait.BufRead.html#method.skip_until
- qué cambia: avanza hasta un byte delimitador sin acumular el contenido.
- ejemplo mínimo:
  ```rust
  reader.skip_until(b'>')?;
  ```
- categoría: perf
- relevancia para un crawler/scraper async: media — saltar cabeceras o preámbulos en streams.
- confianza: alta

### Nuevas variantes de `io::ErrorKind` (1.83 / 1.85)
- versión: 1.83 y 1.85 | estado: estable | edición: no aplica
- fuente: https://doc.rust-lang.org/stable/std/io/enum.ErrorKind.html
- qué cambia: 1.83 añade `StorageFull`, `ReadOnlyFilesystem`, `NotADirectory`, `IsADirectory`,
  `DirectoryNotEmpty`, `ResourceBusy`, `TooManyLinks`, `FileTooLarge`, `NoSpace`-adyacentes y
  errores de red (`NetworkDown`, `HostUnreachable`, `NetworkUnreachable`); 1.85 añade
  `QuotaExceeded` y `CrossesDevices`.
- ejemplo mínimo:
  ```rust
  match std::fs::rename(&tmp, &final_path) {
      Err(e) if e.kind() == ErrorKind::CrossesDevices => copy_then_rename()?,
      Err(e) if e.kind() == ErrorKind::StorageFull => Err(OutputError::NoSpace),
      other => other?,
  }
  ```
- categoría: lógica
- relevancia para un crawler/scraper async: alta — distinguir disco lleno, montaje distinto y
  host inalcanzable sin `raw_os_error()`.
- confianza: alta

### `io::pipe` (1.87)
- versión: 1.87 | estado: estable | edición: no aplica
- fuente: https://doc.rust-lang.org/stable/std/io/fn.pipe.html
- qué cambia: tubería anónima con `PipeReader`/`PipeWriter` convertibles a `Stdio`/`OwnedFd`.
- ejemplo mínimo:
  ```rust
  let (r, w) = std::io::pipe()?;
  ```
- categoría: arquitectura
- relevancia para un crawler/scraper async: baja-media
- confianza: alta

### `File::lock` / `try_lock` / `unlock` (1.89)
- versión: 1.89 | estado: estable | edición: no aplica
- fuente: https://doc.rust-lang.org/stable/std/fs/struct.File.html#method.lock
- qué cambia: bloqueo consultivo exclusivo/compartido entre procesos en std.
- ejemplo mínimo:
  ```rust
  let f = std::fs::File::open(path)?;
  f.lock()?;
  ```
- categoría: arquitectura
- relevancia para un crawler/scraper async: alta — exclusión entre procesos del store de salida.
- confianza: alta

### `Duration::from_mins` / `from_hours` (1.91)
- versión: 1.91 | estado: estable | edición: no aplica
- fuente: https://doc.rust-lang.org/stable/std/time/struct.Duration.html#method.from_mins
- qué cambia: construcción en minutos/horas sin multiplicar segundos.
- ejemplo mínimo:
  ```rust
  const TTL: Duration = Duration::from_mins(5);
  ```
- categoría: ergonomía
- relevancia para un crawler/scraper async: alta — TTLs, timeouts y backoffs.
- confianza: alta

### `PathBuf::add_extension` / `Path::file_prefix` (1.91)
- versión: 1.91 | estado: estable | edición: no aplica
- fuente: https://doc.rust-lang.org/stable/std/path/struct.PathBuf.html#method.add_extension
- qué cambia: añadir extensión conservando la existente, y obtener el prefijo anterior a la
  extensión.
- ejemplo mínimo:
  ```rust
  let part = path.with_added_extension("part");
  ```
- categoría: ergonomía
- relevancia para un crawler/scraper async: media — archivos intermedios `.part`.
- confianza: alta

### `Path::is_empty` / `PathBuf::into_string` (1.98)
- versión: 1.98 | estado: estable | edición: no aplica
- fuente: https://doc.rust-lang.org/stable/std/path/struct.Path.html#method.is_empty
- qué cambia: `is_empty` sin comparar con `Path::new("")`; `into_string` consume el `PathBuf`
  sin clonar en la conversión a `String` válida.
- ejemplo mínimo:
  ```rust
  if out_dir.is_empty() { return Err(CliError::EmptyOutput); }
  ```
- categoría: ergonomía
- relevancia para un crawler/scraper async: media
- confianza: alta

### `std::fs::set_times` / `set_times_nofollow` (1.99)
- versión: 1.99 | estado: estable | edición: no aplica
- fuente: https://doc.rust-lang.org/stable/std/fs/fn.set_times.html
- qué cambia: fijar atime/mtime en una llamada, con variante que no sigue symlinks.
- ejemplo mínimo:
  ```rust
  std::fs::set_times(path, FileTimes::new().set_modified(mtime))?;
  ```
- categoría: ergonomía
- relevancia para un crawler/scraper async: baja
- confianza: alta

### `Path::trim_prefix` y `WSAESHUTDOWN` → `BrokenPipe` (1.100 / 1.97)
- versión: 1.100 / 1.97 | estado: estable | edición: no aplica
- fuente: https://doc.rust-lang.org/stable/std/path/struct.Path.html#method.trim_prefix · https://github.com/rust-lang/rust/pull/155817
- qué cambia: `Path::trim_prefix` quita un prefijo de ruta sin `strip_prefix`; en Windows, escribir
  en un socket cerrado devuelve `BrokenPipe` en lugar de `Other`.
- ejemplo mínimo:
  ```rust
  let rel = path.trim_prefix(&root);
  ```
- categoría: lógica
- relevancia para un crawler/scraper async: media — rutas de salida relativas y detección
  portable de pipe roto.
- confianza: alta
