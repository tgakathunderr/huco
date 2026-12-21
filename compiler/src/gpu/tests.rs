//! Kernels: what the translator accepts and refuses, and that every kernel it
//! makes is valid WGSL (checked with naga, which `wgpu` uses to compile it).

use super::*;

fn translated(src: &str) -> (Kernels, Vec<Diagnostic>) {
    let parsed = crate::parser::parse_source(src);
    assert!(parsed.diagnostics.iter().all(|d| d.is_warning()), "parse: {:?}", parsed.diagnostics);
    let (_, info) = crate::check::check_program_typed(&parsed.program, &parsed.tables, src);
    kernels(&parsed.program, &parsed.tables, &info)
}

/// Fails the test unless naga accepts the kernel with every capability.
fn validate(wgsl: &str) {
    let module = naga::front::wgsl::parse_str(wgsl).unwrap_or_else(|e| panic!("{}\n{wgsl}", e.emit_to_string(wgsl)));
    let mut validator = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all());
    if let Err(e) = validator.validate(&module) {
        panic!("{}\n{wgsl}", e.emit_to_string(wgsl));
    }
}

fn kernel(src: &str) -> Kernel {
    let (kernels, problems) = translated(src);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(kernels.len(), 1);
    let kernel = kernels.into_values().next().unwrap_or_else(|| unreachable!());
    validate(&kernel.wgsl);
    kernel
}

fn refused(src: &str) -> String {
    let (kernels, problems) = translated(src);
    assert!(kernels.is_empty(), "expected a refusal");
    assert_eq!(problems[0].code, "E0218");
    problems[0].message.clone()
}

#[test]
fn integer_each_loop_writes_its_own_item() {
    let k = kernel(
        "let xs be a list of 1, 2 and 3\nset ys to a list of 0, 0 and 0\nlet k be 4\n\
         on the graphics card, for each x in xs, with position p:\n    set item p of ys to x * x + k\n",
    );
    assert!(k.int64 && !k.float64);
    assert_eq!(k.shape, Shape::Each { list: 0 });
    assert_eq!(k.inputs.len(), 3);
    assert!(matches!(k.inputs[1].kind, InputKind::List { elem: Elem::Int, written: true }));
    assert_eq!(k.inputs[2].kind, InputKind::Scalar(Elem::Int));
}

#[test]
fn range_loop_with_while_if_and_phrases() {
    kernel(
        "set counts to a list of 0, 0 and 0\non the graphics card, for each i from 1 to 3:\n    set steps to 0\n    set x to i\n\
         \x20   while x is not 1:\n        if remainder of x and 2 is 0:\n            set x to quotient of x and 2\n\
         \x20       otherwise:\n            set x to 3 * x + 1\n        add 1 to steps\n    set item i of counts to steps\n",
    );
}

#[test]
fn decimal_loop_needs_64_bit_floats() {
    let k = kernel(
        "let xs be a list of 1.5, 2.5\nset ys to a list of 0.0, 0.0\n\
         on the graphics card, for each x in xs, with position p:\n    set item p of ys to square root of x / 2 + absolute value of x\n",
    );
    assert!(k.float64);
}

#[test]
fn mixed_numbers_booleans_and_inner_loops() {
    kernel(
        "let xs be a list of 1.5, 2.5\nset big to a list of false, false\nlet limit be 2\n\
         on the graphics card, for each x in xs, with position p:\n    set total to 0.0\n    for each j from 1 to limit:\n        if j is 2:\n            skip\n        add x to total\n\
         \x20   repeat 3 times:\n        multiply total by 1.5\n    set item p of big to round total > 3 and not (floor of x is 0)\n",
    );
}

#[test]
fn refuses_text() {
    let m = refused("let xs be a list of 1, 2\non the graphics card, for each x in xs:\n    say x\n");
    assert!(m.contains("say"), "{m}");
    let m = refused("let names be a list of \"a\", \"b\"\non the graphics card, for each n in names:\n    let m be n\n");
    assert!(m.contains("Text"), "{m}");
}

#[test]
fn refuses_changing_outside_variables_and_other_items() {
    let m = refused("let xs be a list of 1, 2\nset total to 0\non the graphics card, for each x in xs:\n    add x to total\n");
    assert!(m.contains("total"), "{m}");
    let m = refused("set xs to a list of 1, 2\non the graphics card, for each x in xs, with position p:\n    set item 1 of xs to x\n");
    assert!(m.contains("own item"), "{m}");
}

#[test]
fn refuses_reading_other_items_of_a_written_list() {
    let m = refused(
        "set xs to a list of 1, 2, 3\non the graphics card, for each i from 2 to 3:\n    set item i of xs to item (i - 1) of xs\n",
    );
    assert!(m.contains("only read its own item"), "{m}");
}

#[test]
fn refuses_stop_and_user_phrases() {
    let m = refused("let xs be a list of 1, 2\non the graphics card, for each x in xs:\n    stop\n");
    assert!(m.contains("stop"), "{m}");
    let m = refused(
        "to find double of n (Integer), giving Integer:\n    return n * 2\nset ys to a list of 0, 0\non the graphics card, for each i from 1 to 2:\n    set item i of ys to double of i\n",
    );
    assert!(m.contains("Phrases you write"), "{m}");
}


#[test]
fn refuses_counting_in_decimals() {
    let m = refused("let xs be a list of 1, 2\nset ys to a list of 0.0, 0.0\non the graphics card, for each x in xs, with position p:\n    for each d from 0.5 to 2.5:\n        set item p of ys to d\n");
    assert!(m.contains("counts in Integers"), "{m}");
}

#[test]
fn single_loop_is_a_32_bit_kernel_without_64_bit_floats() {
    let k = kernel(
        "let xs be a list of 0.5 as Single, 1.5 as Single\nset ys to a list of 0 as Single, 0 as Single\nlet scale be 2.5 as Single\n\
         on the graphics card, for each x in xs, with position p:\n    set z to x * x + 0.1\n    divide z by scale\n\
         \x20   set item p of ys to square root of z - (p as Single) + absolute value of (smaller of x and 1)\n\
         \x20   if round z > 3:\n        skip\n",
    );
    assert!(!k.float64, "a Single loop needs no 64-bit floats");
    let kind = |name: &str| k.inputs.iter().find(|i| i.name == name).map(|i| i.kind.clone());
    assert_eq!(kind("ys"), Some(InputKind::List { elem: Elem::Single, written: true }));
    assert_eq!(kind("scale"), Some(InputKind::Scalar(Elem::Single)));
    assert!(k.wgsl.contains("array<f32>") && k.wgsl.contains("0.1f") && !k.wgsl.contains("f64"));
}

#[test]
fn single_mixed_with_decimal_is_refused_by_the_checker() {
    let src = "let s be 1.5 as Single\nset d (Decimal) to 2.5\non the graphics card, for each i from 1 to 2:\n    set t to s + d\n";
    let parsed = crate::parser::parse_source(src);
    let (problems, _) = crate::check::check_program_typed(&parsed.program, &parsed.tables, src);
    assert_eq!(problems.first().map(|p| p.code), Some("E0202"));
}
