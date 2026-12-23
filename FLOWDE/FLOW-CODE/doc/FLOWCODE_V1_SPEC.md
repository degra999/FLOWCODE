# FlowCode v1 Language and Product Specification

This document defines the accepted v1 MVP contract for the FlowCode compiler and interpreter. The numbered 221-entry inventory remains a larger compatibility target; an inventory item is not available merely because it appears here or can be tokenized.

## Product and implementation scope

- The first application target is desktop Flowork OS with Slint as the planned GUI host.
- The CLI is the v1 development and bootstrap interface. WebAssembly/browser or server deployment follows the first GUI path.
- The active toolchain is a self-hosted native Linux x86-64 compiler and toolchain (`bin/flow`, `bin/flowc`, `bin/flow_fmt`, `bin/flow_test`, `bin/flow_debug`, `bin/flow_lsp`, `bin/flow_pkg`, `bin/flow_freestanding`) emitting static W^X ELF64 binaries and deterministic `.flowc` (`FLWC` v1/v2) artifacts.
- The MVP language core accepted in this phase is functions, local bindings, structs, modules, expressions, lists/maps, `Option`/`Result`, branches, loops, and explicit standard-library capabilities.
- User-defined enums/pattern matching, compile-time constants, globals, aliases, user generics/traits, async, FFI, and raw-memory operations are not v1 MVP features. `Option<T>` and `Result<T, E>` remain the only built-in sum types. The limited `#Enum`/`match` bootstrap subset for `#007` and `#015` is separately specified, implemented, and tested, but does not expand the v1 contract; other listed features remain deferred or partial as recorded in the inventory.
- Phase 3F also reaches a Stage 1 → Stage 2 → Stage 3 byte-identical fixed point for a constrained self-hosting compiler core subset. This does not mean the full language compiler is self-hosting; unsupported syntax and residual conformance gaps are tracked in [SELF_HOSTING.md](./SELF_HOSTING.md).

## Canonical spelling and API naming

Keywords and standard-library identifiers are English, case-sensitive, and have no Indonesian aliases. The supported control/declaration spellings include `@`, `#`, `use`, `set`, `yes`, `no`, `loop`, `stop`, `next`, `back`, and `fail`. Standard functions use qualified snake_case names, for example `io.show`, `fs.read`, `collections.at`, `text.trim`, `convert.to_int`, `convert.float_to_int`, `math.abs`, and `sys.now`.

Legacy Indonesian spreadsheet labels are descriptions, not source-level API names. A future implementation must assign one canonical English spelling before adding syntax or a standard-library function; aliases require an explicit compatibility decision and tests.

## Source, declarations, and scope

- Source is UTF-8. Identifiers start with ASCII letter or `_`, followed by ASCII letters, digits, or `_`; names are case-sensitive.
- Indentation is four spaces per block level. Tabs are rejected. `//` starts a single-line comment.
- Functions use `@name parameter:type ...`, with indented bodies. `@main` without parameters is the entry point. Function return types are inferred from `back`; a function without a returned value has type `unit`.
- Structs use `#Name` followed by indented `field:type` declarations. Constructors use positional arguments, for example `User "Mira" 42`.
- Imports use `use name` or `use name as alias` before declarations. Aliases apply to local and standard modules within the importing file; module members are addressed as `alias.member`. Local modules are `name.flow`; public members are accessible, while names beginning with `_` are private. Import resolution stays within the project root.
- A value sent to a new name with `-> name` creates an immutable local binding. `-> set name` creates a mutable binding. Reassignment of immutable bindings is a type error. Branch and loop locals do not escape their block.
- The hosted Safe Core has no global variables, mutable references, or compile-time constant declarations in this MVP. A separate fixed-address global primitive is available only in the opt-in freestanding `@no_std`/`@kernel` target; it is not portable hosted storage or part of `.flowc` v1/v2.
- Top-level `const` remains deferred until the constant-expression grammar, supported value forms, dependency/cycle handling, and compile-time diagnostics are specified. Hosted fixed-address global storage remains outside the portable owned-value model. User pattern matching remains deferred until user-defined sum types and exhaustive-pattern rules exist; `Option<T>`/`Result<T, E>` do not imply pattern syntax.
- User-defined enums, `impl` methods, traits/contracts, type aliases, user generic declarations/bounds, and `module` declarations are not v1 syntax. The current module model is file-based `use`; built-in generic collections do not imply user generics. Revisit these forms with explicit type identity, method/dispatch, module visibility, generic-bound, and exhaustiveness rules before extending the parser.
- Root/parent/current module path qualifiers, capturing closures, reference patterns, unsafe memory access, async/await, FFI, and dynamic dispatch are also outside v1. Imports resolve to project-local files or explicitly imported standard modules; they do not have nested module qualifiers. These deferred features require module-tree, ownership/capture, memory-safety, scheduler, ABI/capability, or trait-object contracts that the current runtime does not provide.
- V1 interpolation is limited to `$identifier`; general format specifiers and formatting directly into a buffer/file are deferred. Compile-time resource inclusion, environment lookup, and literal evaluation are also deferred until a compile-time evaluator, reproducibility/cache rules, project-root policy, and environment allowlist are specified. Runtime string interpolation is not compile-time evaluation.
- V1 collection loops iterate owned collections directly; there is no first-class iterator value, cursor/peek contract, or iterator materialization API. Reference acquisition, mutable references, borrowing, and move semantics are not exposed as language features.
- Loop `stop` exits without producing a loop value; loop-result values are outside v1 because syntax, result typing, and nested-loop rules are unspecified. Interpolation currently supports `$identifier`; general format expressions/specifiers and escaping policy are outside v1. Drop/destructor behavior, dereference customization, thread-safety markers, user operator overloading, conditional compilation, inline hints, C layout, and exported symbol naming remain deferred; their ownership, concurrency, target, backend, or ABI contracts are not part of v1. (`#[test]` for zero-argument `flow test` functions is supported as inventory `#201`, backward-compatible with `@test_*`.)

## Types and errors

Primitive types are `int` (signed 64-bit), `float` (IEEE-754 binary64), `bool`, `string` (UTF-8), and `unit`. Composite types are `list<T>`, `map<string, T>`, user structs, `Option<T>`, and `Result<T, E>`.

- Type inference is local to expressions and function bodies; function parameters require annotations. There are no implicit conversions.
- Collection values are homogeneous. Empty collections need a type inferable from their use.
- Struct, list, map, Option, and Result values use value semantics. No public reference or mutable-reference API is exposed.
- Reading a binding or passing its value to a function does not consume it: source-level values have copy semantics. A copy is logically independent under the immutable-value API; the runtime may share immutable backing storage internally (for example map copy-on-write). FlowCode has no user-visible move operation, stack-type marker, or guarantee that a physical deep copy occurs.
- `io.show` uses human-readable Display formatting. Structs render their declared type followed by named fields in declaration order (`Profile { name: Mira }`); strings are unquoted and unescaped, including inside collections. Every field must itself support Display. This is generated formatting, not a user-defined customization API. `debug.format` remains the separate escaped, type-revealing representation.
- `io.write(string) -> unit` writes the string's UTF-8 bytes to stdout exactly as provided, without adding a newline. `io.show(value) -> unit` retains Display formatting and appends a newline. Both surface writer errors as source-positioned runtime errors; `io.write` does not implicitly flush.
- `io.show_error(string) -> unit` writes the string followed by one newline to the separate stderr writer. It does not write to stdout or implicitly flush; write errors are source-positioned runtime errors. CLI and REPL executions wire stderr separately, runtime convenience entry points default stderr to the host stderr stream, and library callers can inject an error-output writer.
- Potentially failing standard-library calls return `Option` or `Result`; `| fallback` handles absence/error and `| fail name` handles a `Result` error. Unhandled runtime errors stop execution with source-position diagnostics.
- Type and compile-time constant checks reject statically evident integer overflow and integer division/remainder by zero. Dynamic integer overflow and division by zero are runtime errors.

## Operators and expression evaluation

From strongest to weakest:

| Precedence | Operators | Associativity / behavior |
|---:|---|---|
| 1 | field access `.` | left-to-right chaining |
| 2 | unary `-`, `not` | right-associative |
| 3 | `*`, `/`, `%` | left-associative |
| 4 | `+`, `-` | left-associative |
| 5 | `==`, `!=`, `<`, `<=`, `>`, `>=` | left-associative; chained comparisons are not mathematical chains |
| 6 | `and` | left-associative, short-circuit |
| 7 | `or` | left-associative, short-circuit |
| 8 | `| fallback`, `| fail name` | pipeline stage; applies to the preceding result |
| 9 | `-> stage` | pipeline, evaluated left-to-right |

Parentheses and infix assignment are not part of v1. Operators at the same binary precedence evaluate left-to-right. Integer `+`, `-`, `*`, `/`, `%`, and unary negation use checked operations; integer division truncates toward zero. Integer division/remainder by zero is an error. Float division follows IEEE-754, including infinities and NaN. Arithmetic operands must have the same numeric type; `%` requires integers. Equality requires equal types and is structural. Ordering supports two values of the same type among `int`, `float`, or `string`. User structs support generated lexicographic ordering in field declaration order only when every field is an `int`, `string`, or another orderable user struct; recursive type cycles and other field types are rejected. There is no user-defined comparator hook. Ordered comparisons involving scalar NaN are false. `and` and `or` require booleans and do not evaluate an unnecessary right operand.

Pipeline call arguments are simple atoms (literal, name, or field access); calculate compound values in a prior expression. This avoids ambiguous parsing in a language without parentheses.

## Control flow and runtime limits

- A conditional is an expression/condition line followed by `yes ->` and optional `no ->` blocks. The condition must be `bool`.
- `loop int` runs a non-negative fixed number of times; `loop bool` repeats while true; `collection -> loop item` iterates values in collection order.
- `stop` exits the nearest loop without a value. `next` continues it. Returning a value from a loop is not supported.
- `back` returns from the current function. It is invalid outside a function return context.
- The interpreter limits call depth to 256 and total evaluated work to 1,000,000 steps. This is not a wall-clock, memory, or OS sandbox.

## Debug formatting (inventory 185)

`debug.format(value) -> string` accepts any statically known FlowCode value and returns a deterministic, type-revealing representation for diagnostics and tests. Primitive numbers, booleans, and `unit` use their ordinary spelling; strings are quoted and escaped. Lists use bracket notation, maps use quoted keys in lexicographic order, sets and priority queues name their collection kind, structs include their declared type and field names, and Option/Result values include their variant. Struct fields retain declaration order. This API is separate from `io.show` and `convert.to_str`; it does not introduce user-defined formatting behavior. Representation details are stable for this v1 API and have acceptance tests.

`debug.print(value) -> unit` writes `debug.format(value)` to stderr, prefixed with the project-relative source path and one-based line and column of the call expression. For direct library executions without source-file metadata, the prefix uses `<source:N>` where `N` is the source ID. It does not write to stdout; stderr write failures are reported as source-positioned runtime errors.

`debug.assert(condition: bool) -> unit` continues normally when the condition is true. When false, it stops the current run with the source-positioned runtime error `assertion failed`; it does not panic the host process. The checker rejects non-boolean conditions.

`debug.fail(message: string) -> unit` always stops the current run with the supplied source-positioned error message. It does not unwind or panic the host; the CLI renders the runtime error and exits unsuccessfully. The checker requires exactly one string argument. Since `fail` is also a pipeline error-handler keyword, it is accepted as a module member name after `.` (for example, `message -> debug.fail`).

`debug.todo() -> unit`, `debug.unimplemented() -> unit`, and `debug.unreachable() -> unit` are zero-argument markers for unfinished work, intentionally unimplemented code, and logically unreachable branches. Reaching any marker stops the current run with a distinct source-positioned runtime error; none panics or unwinds the host. Their return type is `unit`, and their fatal behavior is intentional even if the caller appears to discard the result.

`sys.target_os() -> string` returns the target OS string compiled into the FlowCode runtime (for example, `linux`). It describes the runtime binary's compile target and does not probe the current host at runtime. It accepts no arguments.

## Generated structural behaviors (inventory 196)

User structs receive the built-in structural equality behavior by default. `io.show` generates Display output from declaration-ordered field names and values, and `debug.format` generates the stable escaped Debug representation. Eligible structs also receive lexicographic ordering when all fields are `int`, `string`, or eligible nested structs. No derive annotation, user-defined trait implementation, or custom comparator syntax exists in v1.

## Capability and platform decisions

| Capability | v1 decision |
|---|---|
| Filesystem | Available only through explicit `fs` calls and confined to the entry project's canonical root, including symlink checks. |
| CLI arguments | `sys.args` returns UTF-8 arguments after `--` in `flow run <file> [CLI options] -- <program args...>`; non-UTF-8 arguments fail explicitly and no ambient process arguments are exposed. |
| Process execution | `sys.run` is denied by default; CLI opt-in passes argv directly without a shell. It remains partial: execution is capped at 10 seconds, stdout/stderr capture at 1 MiB per stream, and the child receives only a cleared, allowlisted environment; timeout termination and parent-environment isolation have automated tests. Caller-controlled cancellation and OS sandboxing are not provided. |
| Environment and working directory | Not exposed. Runtime does not leak host environment variables or process cwd; filesystem operations use the canonical project root. |
| Time | `sys.now` returns Unix epoch milliseconds from the wall clock and is not monotonic. `sys.wait` accepts bounded non-negative integer milliseconds; there is no Duration or elapsed timer API. |
| Network sockets | Not exposed; TCP/UDP require explicit capability, resource, timeout, and socket-lifecycle contracts. |
| Threads and synchronization (join/results, yield, park/unpark, CPU count, locks, channels, atomics, once/lazy globals, barriers) | Deferred until cross-thread ownership/type-safety, scheduling, result/error delivery, cancellation, backpressure, deadlock/re-entrancy, and shutdown semantics are specified and tested. |
| Raw pointers, arbitrary memory access, `memcpy`/`memmove`, pinning | Excluded from safe v1. No source-level escape hatch is accepted. |
| FFI and C layout/symbol guarantees | Deferred. The standalone C ABI experiment is not a FlowCode FFI contract. |
| Compile-time filesystem/environment access | Not supported; build inputs must remain reproducible and explicit. |
| GPU/distributed execution and obfuscation | Not a v1 requirement. |

These are intentional boundaries, not silent omissions. An inventory entry involving a deferred capability stays unchecked until a separate threat model, capability contract, semantics, and acceptance tests exist.

`sys.args` is a `list<string>` supplied explicitly by the CLI after the `--` separator. CLI flags are parsed before that separator and are not visible to the program. The CLI rejects non-UTF-8 arguments instead of panicking or converting lossily. Hosts using the runtime library may supply an argument list directly; the REPL supplies an empty list. `sys.now` is a wall-clock timestamp and must not be used to measure elapsed time.

## Numeric standard-library API (Phase 2 batch)

- `math.pow` accepts either two `int` values or two `float` values. Integer powers return `Result<int, MathError>` and reject negative exponents, exponents outside `u32`, and overflow. Float powers use IEEE-754 `powf` behavior and return `float`; mixed numeric types are a type error.
- `math.sqrt`, `math.cbrt`, `math.sin`, `math.cos`, and `math.tan` accept `float` and return `float`. Trigonometric inputs are radians. Domain and non-finite results follow IEEE-754 (`sqrt` of a negative number produces NaN).
- `math.round`, `math.floor`, `math.ceil`, and `math.trunc` accept `float` and return `Result<int, RangeError>`. `round` uses ties away from zero; the others apply the named operation before conversion. NaN, infinity, or a result outside signed 64-bit range returns `RangeError`.
- `math.clamp(value, min, max)` accepts three matching numeric values and returns `Result<T, RangeError>`. Bounds must be ordered; NaN bounds are invalid. A NaN float value remains NaN.
- `math.is_nan`, `math.is_infinite`, and `math.is_finite` accept `float` and return `bool`.
- `convert.int_to_float(int) -> float` uses IEEE-754 binary64 conversion and may lose integer precision for values outside the exactly representable range. `convert.float_to_int(float) -> Result<int, RangeError>` truncates toward zero; NaN, infinity, or a truncated value outside signed 64-bit range returns `RangeError`. Both conversions are explicit; no implicit numeric conversion occurs.
- Integer overflow policies accept signed 64-bit `int` values. `math.checked_add`, `checked_sub`, `checked_mul`, `checked_div`, `checked_rem`, and `checked_neg` return `Option<int>`; overflow and division by zero return `None`.
- `math.saturating_add`, `saturating_sub`, `saturating_mul`, and `saturating_neg` clamp overflow to the signed 64-bit minimum or maximum. Their `wrapping_*` counterparts return the two's-complement wrapped value. For `i64::MIN / -1`, saturating division returns `i64::MAX`, wrapping division returns `i64::MIN`, and either remainder operation returns `0`.
- `math.saturating_div`, `saturating_rem`, `wrapping_div`, and `wrapping_rem` return `Result<int, MathError>` so division by zero is reported instead of silently converted to a value. `checked_div` and `checked_rem` use `None` for zero divisors.

## Character standard-library API (Phase 2 batch)

The `char` module accepts strings because FlowCode does not yet have a standalone `char` type. `char.is_alphabetic`, `char.is_numeric`, `char.is_alphanumeric`, `char.is_whitespace`, `char.is_uppercase`, and `char.is_lowercase` each return `bool` and use Unicode scalar-value classification. An input that is not exactly one Unicode scalar returns `false`. `char.digit_value` returns `Option<int>` and recognizes only one ASCII base-10 digit (`0`–`9`); empty, multi-scalar, or non-ASCII digit strings return `None`.

## Text and Unicode standard-library API (Phase 2 batch)

Strings are immutable UTF-8 values. `text.append`, `text.clear`, `text.remove_last`, `text.insert`, and `text.remove` return new strings; none mutate a binding. `text.last` returns the last Unicode scalar as a one-scalar string in `Option<string>`, and `text.remove_last` returns the input unchanged when it is empty. Insert/remove indices are zero-based Unicode scalar indices: insert accepts the end position, while remove requires an existing scalar. Invalid indices return `Result<string, BoundsError>`.

`text.byte_length` returns UTF-8 bytes; `text.bytes` returns those bytes as `list<int>` values in the range 0–255; `collections.count` on a string counts Unicode scalars. `text.is_empty` tests whether there are zero bytes. `text.contains`, `text.starts_with`, and `text.ends_with` use literal UTF-8 substring matching. `text.find` returns `Option<int>` containing the first matching UTF-8 byte index; an empty search string matches at byte index zero. These byte offsets are suitable for slicing only when the offset is a UTF-8 scalar boundary.

`text.replace` replaces all non-overlapping occurrences and leaves the input unchanged when the search string is empty. `text.trim` removes Unicode whitespace from both ends, `text.upper`/`text.lower` apply Unicode casing and may change byte length, and `text.split ""` yields Unicode-scalar strings. Use `text.bytes` when iteration over UTF-8 bytes is required; these are byte values, not raw pointers or mutable memory. `text.join` joins a list of strings with the requested delimiter.

## List standard-library API (Phase 2 batch)

Lists are immutable values at the language level: mutation-like standard functions return a new list and leave their input unchanged. `collections.list_new` creates an empty list; `collections.list_with_capacity(int)` reserves capacity and returns `Result<list<T>, CapacityError>`. Negative, unrepresentable, or unallocatable capacities return `CapacityError`. Since local type annotations are not part of v1, an empty list's element type must be established by a typed fallback/context or a typed operation in the same pipeline before binding it (for example `collections.list_new -> collections.add 3 -> values`).

`collections.add` appends one element; `remove_last` removes the last element and is a no-op on an empty list; `last` returns `Option<T>`. `insert` accepts indices from zero through list length, while `swap_remove` requires an existing index and moves the final element into the removed slot. Invalid indices return `Result<list<T>, BoundsError>`. `collections.clear` returns an empty collection while preserving its type. `collections.extend(list<T>, list<T>) -> list<T>` eagerly concatenates left then right, accepts empty lists, requires matching element types, and returns a new list without changing either input. It is not a lazy iterator or borrowing API.

`collections.contains` uses structural value equality. `reverse` reverses all elements. `sort` accepts integer or string lists and lists of orderable user structs; it orders ascending by numeric order, UTF-8 lexicographic order, or the struct's lexicographic field order respectively. `dedup` removes only adjacent equal values and preserves first occurrences; sort then dedup can be used to produce sorted unique integer/string values. `collections.clear` returns an empty list, set, priority queue, or map while preserving its type. Operations preserve source values and list order unless explicitly described otherwise.

To traverse a list in reverse order, pass it through `collections.reverse` and loop over the returned list. The original immutable list is preserved; reversing costs O(n) time and space with the current `Vec<Value>` runtime.

`collections.take(list<T>, n)` returns the first `n` elements and `collections.skip(list<T>, n)` returns the remainder, both as `Result<list<T>, BoundsError>`. Counts above the list length are clamped to its length; negative counts return `BoundsError`. Both operations preserve the input list, and a zero count returns an empty prefix or the unchanged list respectively. Their runtime copies only the resulting slice, with O(k) cost for `take` and O(n-k) for `skip` after bounds normalization.

The following owned list operations provide slice-style algorithms without exposing borrowed slices or references:

- `collections.chunks(list<T>, size) -> Result<list<list<T>>, BoundsError>` partitions into non-overlapping chunks; the last chunk may be shorter. `size` must be positive. Empty input yields an empty list.
- `collections.windows(list<T>, size) -> Result<list<list<T>>, BoundsError>` returns overlapping consecutive windows. `size` must be positive; a size greater than the list length returns an empty list.
- `collections.split_at(list<T>, index) -> Result<list<list<T>>, BoundsError>` returns a two-element list containing the prefix and suffix. `index` must be between zero and list length inclusive.
- `collections.binary_search(list<int|string>, value) -> Option<int>` requires an ascending list of the matching primitive type. It returns the first matching zero-based index (including when duplicates exist), or `None`; it performs O(log n) comparisons. Sorted order is a caller precondition and is not checked at runtime.
- `collections.copy(list<T>) -> list<T>` returns an independent owned value copy. Lists are already immutable value-semantic values, so this operation has no observable mutation/aliasing difference; it costs O(n).
- `collections.fill(list<T>, value:T) -> list<T>` returns a list of the same length with every element replaced by a copy of `value`. The input is unchanged and the operation takes O(n) time and space.

Chunking is O(n) in total elements; materialized windows are O(n·size) because each overlapping window owns its contents. Splitting, copying, and filling are O(n). These are eager owned results rather than zero-copy borrowed slices; callers pay the allocation/copy cost explicitly.

`collections.enumerate` and `collections.zip` are not v1 APIs. Both require a pair/tuple result type, which v1 does not define; zip would also require an explicit unequal-length policy. The checker rejects these names rather than returning an untyped nested list or silently truncating inputs. Revisit after tuple types and iterator semantics have an accepted contract.

`collections.sum` and `collections.product` accept `list<int>` and return `Result<int, OverflowError>` using checked arithmetic; overflow is reported rather than wrapping. The empty-list identities are 0 for sum and 1 for product. `collections.count` returns the number of items and accepts lists, sets, priority queues, maps, and strings. Integer reductions take O(n) time and O(1) additional space.

`collections.min` and `collections.max` accept `list<int>` or `list<string>` and return `Option<T>`; an empty list returns `None`. Integer ordering is numeric and string ordering is UTF-8 lexicographic. Other element types, including floats (which do not provide a total order in the presence of NaN), are rejected. Each operation scans the list once in O(n) time and O(1) additional space.

`collections.find(list<T>, value)` returns the first equal value as `Option<T>`, and `collections.index_of(list<T>, value)` returns its zero-based first index as `Option<int>`. Both use structural equality and return `None` when no value matches. Lists remain unchanged; both scan from the beginning in O(n) worst-case time.

`collections.flatten(list<list<T>>) -> list<T>` concatenates nested lists in outer/inner traversal order. Empty inner and outer lists contribute no values. It returns an owned flat list and does not mutate the source; runtime and output space are O(total elements).

`collections.any(list<bool>)` returns true when at least one element is true; `collections.all(list<bool>)` returns true only when every element is true. Their empty-list identities are false and true respectively. To transform, filter, or act on arbitrary lists without closure/function values, use `list | map call transform extra_args...`, `list | filter call predicate extra_args...`, `list | filter_map call transform extra_args...`, or `list | for_each call action extra_args...`. A callback receives each element as its first argument, followed by the extra arguments; filter predicates must return `bool`, filter-map callbacks must return `Option<T>`, and for-each actions must return `unit`. Extra arguments are evaluated once when the stage runs; the callback runs once per element, in list order. Map returns a new list of callback results; filter preserves accepted values; filter-map unwraps `Some` results and skips `None`; for-each returns `unit` and retains callback side effects. Empty input does not invoke the callback (and produces an empty list for map/filter/filter-map). This does not add lambda or closure syntax. `list | fold call reducer initial extra_args...` evaluates the initial accumulator and each extra argument once, then calls the named reducer with `(accumulator, element, extra_args...)` for each list element in order. The reducer must return the accumulator's type; `fold` returns the final accumulator, or the initial value unchanged for an empty list. `| map call` on `Option`/`Result` retains its existing wrapper-mapping semantics.

`option.unwrap(Option<T>)` returns the contained `T`, and `result.unwrap(Result<T, E>)` returns the successful `T`. Their `option.expect(Option<T>, string)` and `result.expect(Result<T, E>, string)` variants behave the same on success and use the provided message in a source-positioned runtime error on `None`/`Err`; the Result variant also includes the displayed error value. Failure stops the current run and does not panic the host process. Prefer pipeline fallback/error handling when absence or failure is recoverable. Propagation that exits only the current function is not supported by these operations.

The pipeline form `value | fallback` unwraps a `Some`/`Ok` value or evaluates the fallback atom for `None`/`Err`. The fallback must have the same type as the wrapped success value; the checker enforces this for both variants. The fallback expression is evaluated only on absence/failure. This is a value fallback, not an error handler: use `| fail name` when the error payload must be inspected.

Use `value | call function_name args...` to lazily call a named function when an `Option` is `None` or a `Result` is `Err`. The function receives only the explicitly supplied arguments (not the wrapped value or error), and its return type must match the wrapped success type. Calls and their arguments are not evaluated for `Some`/`Ok`. This form supports named functions, not closures or function values; use `| fail name` to branch on an error payload.

The standard modules also provide `option.unwrap_or_default_int/float/bool/string` and `result.unwrap_or_default_int/float/bool/string`. They return the contained success value or the primitive default (`0`, `0.0`, `false`, or `""`) for `None`/`Err`; each operation is statically restricted to its matching wrapper payload type.

`option.is_some`/`is_none` and `result.is_ok`/`is_err` return status booleans. `result.to_option` keeps an `Ok(T)` as `Some(T)` and converts `Err` to `None`, intentionally discarding the error. `option.ok_or(option, error)` converts `Some(T)` to `Ok(T)` and `None` to `Err(error)`.

The lazy callback stages `| map call function args...`, `| map_err call function args...`, and `| and_then call function args...` operate on wrapped values without requiring closure syntax. `map` transforms the success payload while preserving the wrapper; `map_err` transforms only a `Result` error; `and_then` chains a callback returning the same wrapper kind (and the same `Result` error type). The callback receives the payload first, then explicit arguments. It and those arguments run only for the variant being transformed.

`| propagate` is allowed in non-`main` functions: `Some`/`Ok` is unwrapped and continues the pipeline, while `None`/`Err` returns the original wrapper immediately from the current function. The inferred function return type must therefore agree with that wrapper. Main cannot propagate because it has no typed wrapper return contract.

`fs.read_bytes(path)` returns `Result<list<int>, IoError>` and reads arbitrary file contents without UTF-8 decoding. Byte values are unsigned 0–255 integers. It uses the same project-root path checks as other filesystem operations.

Filesystem writes and mutations use `fs.write(content, path)`, `fs.copy(source, destination)`, `fs.rename(source, destination)`, `fs.remove(path)`, `fs.remove_dir_all(path)`, and `fs.create_dir_all(path)`. Every operation returns `Result<unit, IoError>`. Sources and existing targets must canonicalize inside the project root; destination parent directories must already exist except for `create_dir_all`. Recursive removal refuses the project root and refuses a final symbolic link.

`fs.read_dir(path)` returns a sorted `list<string>` of UTF-8 entry basenames, not recursively traversed paths; a non-UTF-8 name returns `Err` instead of lossy conversion. `fs.metadata(path)` returns `Result<FileMetadata, IoError>` with `is_file`, `is_dir`, `is_readonly`, `size_bytes`, and `modified_ms` fields. Size/time conversions that exceed FlowCode's signed `int` range are errors. `io.ask()` reads one UTF-8 line from buffered stdin, strips LF or CRLF, and returns an error on EOF or invalid UTF-8.

`io.flush()` flushes the host output writer and returns `unit`, surfacing writer errors. `fs.exists`, `fs.is_file`, and `fs.is_dir` return `Result<bool, IoError>`; a missing path is `Ok(false)`, while a path outside the project root is `Err`. Pure path helpers use platform `Path` behavior: `fs.join(base, child) -> string`, and `fs.parent`, `fs.file_name`, and `fs.extension` return `Option<string>`. These helpers do not grant filesystem access; later I/O validates the resulting path as usual.

The CLI reports a non-fatal checker warning when a statement directly discards the return value of a user function or standard-library function. Binding the result, passing it to another operation, or returning it consumes the value and does not warn; functions returning `unit` are excluded. Use `flow check` or `flow run` with `--no-warnings` to suppress warnings only. This is a conservative statement-level analysis and does not infer that every value-producing expression must be used.

First-class file handles, open modes such as append, and explicit buffered streaming are deferred. They require a specified ownership/close policy, resource-exhaustion behavior, and streaming/error contract; whole-file `fs.read`/`write` APIs do not imply those guarantees.

Borrowed access to an `Option`/`Result` payload is deferred: v1 has no reference type, borrow checker, or lifetime semantics, and returning a borrowed view from the current owned runtime values would imply guarantees the language cannot enforce.

Generic/collection default values remain partial/deferred until type-default rules are specified. There is no explicit memory-free operation: immutable values follow runtime ownership/drop, and map storage may be shared internally with copy-on-write.

The runtime owns heap allocation and value lifetimes; v1 does not expose pointer/heap allocation, explicit free, runtime memory-size introspection, mutable binding swap/take, reference counting, or interior-mutability APIs. Map storage is an implementation detail: immutable reads share an `Arc<BTreeMap<...>>`, while edits use copy-on-write to preserve prior map values. This does not promise a stable allocation layout or user-visible reference count. Thread spawning and cross-thread ownership are deferred until type safety, result delivery, cancellation, and shutdown semantics are specified.

List operations are implemented over the current owned `Vec<Value>` representation: reading the last item/count is O(1); contains, reverse, clear, and dedup are O(n); sorting is O(n log n); insert, indexed removal, swap-remove, and extend are O(n) in this immutable interpreter because they clone the source list. Capacity reservation is subject to allocator/platform limits and returns an error instead of panicking.

Double-ended queue behavior uses the same immutable `list<T>` representation; there is no separate queue type. `collections.prepend(list, value)` adds at the front, while `collections.add(list, value)` adds at the back. `collections.remove_first(list)` and `collections.remove_last(list)` return a new list without the corresponding end element and leave the input unchanged; removing from an empty list is a no-op. Front insertion/removal and back insertion/removal are O(n) with the current `Vec<Value>` representation and immutable semantics.

Maps are immutable sorted maps keyed by strings. `collections.contains_key(map, key)` returns whether the key exists. `collections.get_or(map, key, default)` returns the stored value or a value-typed default without changing the map; `collections.get` remains the explicit `Option<T>` API. `collections.keys(map)` returns the keys as `list<string>`, and `collections.values(map)` returns the corresponding values as `list<T>`. Both lists use the same lexicographic key order, so keys and values can be traversed together using matching indices; the existing collection loop iterates either list in order. Map order is lexicographic because the runtime uses `BTreeMap`. The interpreter shares map storage on reads and uses copy-on-write for edits; preserving an older immutable map version still requires copying its tree when an edit occurs.

Sets are immutable, ordered unique collections of `int`, `string`, or user structs whose fields support generated structural ordering, expressed in type annotations as `Set<int>`, `Set<string>`, or `Set<#Point>`; the lowercase spelling `set` is reserved for mutable binding declarations. `collections.set_new` creates an initially untyped empty set, and `set_add` infers its element type; duplicates are ignored. `set_remove` leaves the set unchanged when an element is absent, and `set_contains` returns `bool`. `set_union`, `set_intersection`, and `set_difference` require matching element types and return new sets. `set_values` returns a sorted `list<T>`, and collection loops may iterate a set directly in ascending order. `collections.count` and `clear` also accept sets. Element ordering is numeric for integers, UTF-8 lexicographic for strings, and declaration-order lexicographic for eligible structs; mixed or non-orderable types are rejected. Set operations preserve prior values. The current sorted-vector representation uses O(log n) comparisons for membership/insertion-position lookup, O(n) insertion/removal due to shifting, O(n + m) set algebra, and O(n) for `set_values`.

Priority queues are immutable max-heaps of `int` or `string`, written as `PriorityQueue<int>` or `PriorityQueue<string>`. `collections.priority_queue_new` creates an untyped empty queue; `priority_queue_push` infers its type and returns a new queue. `priority_queue_peek` returns the greatest item as `Option<T>`; `priority_queue_remove_max` returns a new queue without that item and is a no-op on an empty queue. Since these operations do not mutate their input, bind their returned queues to keep changes. `priority_queue_values` returns a list in descending priority order, and collection loops iterate queues in that same order. `collections.count` and `clear` also accept priority queues. Ordering is numeric for integers and UTF-8 lexicographic for strings; mixed or other element types are rejected. The runtime stores a binary max-heap in `Vec<Value>`; heap maintenance is O(log n), but immutable push/removal currently clone the heap and therefore take O(n) overall. `peek` is O(1), while producing descending values takes O(n log n).

## Inventory classification and current MVP evidence

The 221 numbered entries in [`ROADMAP.md`](./ROADMAP.md) are the canonical tracking IDs. Their coarse implementation domains are:

| Inventory range | Domain |
|---|---|
| 001–030 | Language declarations, types, modules, ownership, async, FFI, and dynamic dispatch |
| 031–047 | I/O, diagnostics, assertions, and compile-time facilities |
| 048–062 | Numeric operations and character classification/conversion |
| 063–077 | Text and Unicode |
| 078–118 | Lists, maps, sets, queues, slices/iterators, and collection algorithms |
| 119–131 | Option/Result and error propagation |
| 132–148 | Files, paths, terminal I/O, and data duplication |
| 149–161 | Conversions, defaults, ownership, and memory-management helpers |
| 162–173 | Threads and synchronization |
| 174–184 | CLI, environment, process, clock, duration, and networking |
| 185–203 | Type behaviors, operators, attributes, and test/compiler controls |
| 204–210 | Slice algorithms and text joining |
| 211–221 | OS strings, C ABI/raw memory, fatal-error handling, and stack traces |

The full inventory matrix is maintained in [`FEATURE_MATRIX.md`](./FEATURE_MATRIX.md). Every row has an ID, legacy requirement, category, MVP/API decision, dependency, and either current test evidence or required acceptance-test shape. A deferred row explicitly has no v1 source spelling or capability; it must receive a canonical API and concrete acceptance tests before implementation.

Current MVP evidence is deliberately narrower than the inventory:

| MVP capability | Implementation | Acceptance evidence |
|---|---|---|
| Functions, immutable/mutable locals, branches, loops, return, stop/next | `src/parser.rs`, `src/checker.rs`, `src/runtime.rs` | `tests/parser.rs`, `tests/checker.rs`, `tests/runtime.rs` |
| Structs, field access, modules and visibility | `src/parser.rs`, `src/modules.rs`, `src/checker.rs` | `tests/parser.rs`, `tests/modules.rs`, `tests/checker.rs` |
| Expressions, arithmetic, comparisons, boolean short-circuit, checked integer errors | `src/parser.rs`, `src/checker.rs`, `src/runtime.rs` | `tests/parser.rs`, `tests/checker.rs`, `tests/runtime.rs` |
| Lists/maps and supported collection operations | `src/checker.rs`, `src/runtime.rs` | `tests/runtime.rs` |
| Option/Result, fallback and error handlers | `src/checker.rs`, `src/runtime.rs` | `tests/checker.rs`, `tests/runtime.rs` |
| Explicit I/O, file-root confinement, opt-in process | `src/runtime.rs` | `tests/runtime.rs` |

The audited language/type entries 001–030 are resolved in `FEATURE_MATRIX.md`: declarations, locals, branches, loops, return, structs, imports, and visibility have MVP evidence; `stop` does not return a value; primitive conversion is supported (`convert.to_int`/`to_float`/`to_str`/`int_to_float`/`float_to_int`); compile-time constants, hosted globals, module declarations, aliases, user generics/traits, closures, async, FFI, and dynamic dispatch have no accepted v1 spelling and remain deferred. Fixed-address globals are supported only in the separate freestanding kernel DSL (`#005`), outside the v1 hosted language contract. Minimal `#Enum` + exhaustive `match` (`#015`, `#007`) exist solely as a Phase 3F bootstrap extension outside the v1 contract.

Inventory checkboxes track verified individual features, not Phase 2 completion as a whole. Matrix status is not a completion claim: `Partial MVP` means only the named subset is present, and `Deferred / not in MVP` means there is no accepted v1 API for that entry. A complete Phase 2 audit remains a separate exit criterion.

## Acceptance and performance policy

Every accepted syntax/API feature requires positive and negative parser/type-checker cases, runtime behavior and edge-case tests where it executes, and a documented example. For measurable execution logic, compare equivalent algorithms, inputs, outputs, and correctness checks on the same machine and toolchain; report warmup, sample count, workload size, and median. If a meaningful comparison is impossible, record why as N/A rather than treating unrelated microbenchmarks as equivalent.

The end-to-end task-summary workload lives in `examples/phase1/11-task-summary.flow` and is exercised continuously by `scripts/verify.sh` and `scripts/conformance.py`.

## Compiler pipeline contract

The compiler frontend boundary is the checked project, not raw source or an unchecked AST. It resolves an entry project through the root-confined module loader, parses every source with stable per-load source IDs, performs type checking, and preserves non-fatal warnings separately from errors. Warnings never turn a valid project into a failure.

The self-hosted pipeline performs: project loading and module resolution; parse and type checking; deterministic `.flowc` (`FLWC` v1/v2) artifact emission; and direct static W^X Linux x86-64 ELF64 code generation with a conservative mark-sweep reclaiming GC. Its FNV-1a64 checksum detects accidental corruption only and is not cryptographic authentication. Runtime capabilities must remain explicit and must not be widened by lowering.

For reproducible artifacts, the prototype records no timestamps, host environment, or absolute build paths and verifies deterministic serialization for identical inputs. Compiler diagnostics use source IDs mapped back to project paths; runtime diagnostics preserve source spans through lowering. `.flowc` versions are prototype format/ABI markers, not a compatibility guarantee across crate versions.

## Architectural decisions locked (2026-12-19)

The following project-owner-approved decisions govern the transition from Phase 2 to Phase 3 and beyond. They lock boundaries without misrepresenting partial or deferred inventory items as completed:

1. **v1 partial-scope boundary lock (unblocks Phase 3A):**
   - Do not delay compiler development waiting for all 221 historical inventory items. Safe Core v1 was sufficient to begin Typed IR (Phase 3A); the current matrix stands at 137 supported entries (including Phase 3F bootstrap `#007`/`#015`, `#201`, and `#221` tooling) plus `#161` internal CoW detail.
   - `#011` (`stop` without loop-result value), `#033` (`$identifier` string interpolation only), `#151` (primitive `Option`/`Result` defaults only), and `#155` (no binding take/reset operation) remain **locked at their current partial v1 scope**; residual capabilities stay deferred to v2+ and remain unchecked (`PARTIAL`) in the inventory matrix.
   - `#177` (`sys.run`) remains **partial and capability-gated** (`--allow-process`, argv without shell) for v1. A 10-second timeout, 1 MiB per-stream output cap, and cleared child environment with an allowlist are implemented and tested; caller-controlled cancellation and OS sandboxing remain hardening work before production/untrusted distribution (Phase 5C).

2. **First production compiler backend strategy (Phase 3B/3C):**
   - FlowCode compiles directly through its self-hosted compiler (`bin/flowc`) to deterministic `.flowc` (`FLWC` v1/v2) bytecode and static W^X native x86-64 ELF64 executables.
   - Rationale: faster differential parity against the existing AST interpreter (`src/runtime.rs`), smaller reproducible artifacts, straightforward source-map debugging for `flow debug` (Phase 3E), and cleaner portability across Flowork OS desktop targets and future WebAssembly targets (Phase 6). *(Updated 2026-12-21: pure-FlowCode native x86-64 self-hosting now supersedes the old AOT planning draft — see [NATIVE_ABI_V1.md](./NATIVE_ABI_V1.md) and [SELF_HOSTING.md](./SELF_HOSTING.md).)*

3. **Self-hosting and language-ergonomics sequencing (Phase 3F / Phase 4):**
   - Complete Phases 3A–3E (Typed IR, serialized bytecode backend, `flow test`, `flow debug`) and run early **Phase 4 Slint GUI dogfooding** before starting the self-hosted Stage 1 compiler in FlowCode (Phase 3F).
   - Before writing the Stage 1 compiler in FlowCode, explicitly evaluate and decide whether minimal **user-defined `enum` + exhaustive `match` (`#015`, `#007`)** should be introduced first, since implementing a lexer, parser, IR, and checker without tagged unions would impose high complexity and defect risk.
