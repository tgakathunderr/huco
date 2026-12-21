//! The runtime functions compiled code calls: their symbols, signatures and
//! addresses. Arguments are passed in this order: the constants carried by the
//! `Rt` variant, the operands, the array (pointer and length), then the site.

use cranelift_codegen::ir::{types, Type};

use super::mir::{Cmp, FailKind, MTy, Rt, UpdateOp};
use super::runtime as r;
use super::runtime_paths as p;
use super::runtime_records as rec;
use super::runtime_values as v;

pub(super) const I64: Type = types::I64;
pub(super) const F64: Type = types::F64;
pub(super) const F32: Type = types::F32;
pub(super) const I8: Type = types::I8;

/// A runtime function and how to call it.
pub(super) struct RtFn {
    pub name: &'static str,
    pub consts: Vec<i64>,
    pub params: &'static [Type],
    pub array: bool,
    pub site: bool,
    pub ret: Option<Type>,
    pub addr: *const u8,
}

impl RtFn {
    /// The machine-level parameter types, in calling order.
    pub fn signature_params(&self) -> Vec<Type> {
        let mut ps = vec![I64; self.consts.len()];
        ps.extend_from_slice(self.params);
        if self.array {
            ps.extend([I64, I64]);
        }
        if self.site {
            ps.push(I64);
        }
        ps
    }
}

struct Spec {
    params: &'static [Type],
    ret: Option<Type>,
    site: bool,
}

const fn spec(params: &'static [Type], ret: Option<Type>, site: bool) -> Spec {
    Spec { params, ret, site }
}

fn make(name: &'static str, consts: Vec<i64>, s: Spec, addr: *const u8) -> RtFn {
    RtFn { name, consts, params: s.params, array: false, site: s.site, ret: s.ret, addr }
}

fn with_array(f: RtFn) -> RtFn {
    RtFn { array: true, ..f }
}

const NONE: Spec = spec(&[], None, false);
const VAL_TO_VAL: Spec = spec(&[I64], Some(I64), false);
const VAL_TO_BOOL: Spec = spec(&[I64], Some(I8), false);
const TWO_TO_VAL: Spec = spec(&[I64, I64], Some(I64), false);
const DEC_TO_INT_SITE: Spec = spec(&[F64], Some(I64), true);

pub(super) fn rt_fn(rt: Rt) -> RtFn {
    if let Some(f) = output_and_failures(rt) {
        return f;
    }
    if let Some(f) = numbers_and_calls(rt) {
        return f;
    }
    values(rt)
}

fn output_and_failures(rt: Rt) -> Option<RtFn> {
    Some(match rt {
        Rt::WriteText(id) => make("rt_write_text", vec![id.into()], NONE, r::rt_write_text as *const u8),
        Rt::WriteInt => make("rt_write_int", vec![], spec(&[I64], None, false), r::rt_write_int as *const u8),
        Rt::WriteDec => make("rt_write_dec", vec![], spec(&[F64], None, false), r::rt_write_dec as *const u8),
        Rt::WriteBool => make("rt_write_bool", vec![], spec(&[I8], None, false), r::rt_write_bool as *const u8),
        Rt::WriteVal => make("rt_write_val", vec![], spec(&[I64], None, false), r::rt_write_val as *const u8),
        Rt::Newline => make("rt_newline", vec![], NONE, r::rt_newline as *const u8),
        Rt::Fail(k) => make("rt_fail", vec![k as i64], spec(&[], None, true), r::rt_fail as *const u8),
        Rt::FailNoValue(id) => make("rt_fail_no_value", vec![id.into()], NONE, r::rt_fail_no_value as *const u8),
        Rt::FailValue => make("rt_fail_value", vec![], spec(&[I64], None, true), r::rt_fail_value as *const u8),
        Rt::CheckFailed(id) => make("rt_check_failed", vec![id.into()], spec(&[], None, true), r::rt_check_failed as *const u8),
        Rt::CheckFailedSides(id) => {
            make("rt_check_failed_sides", vec![id.into()], spec(&[I64, I64], None, true), r::rt_check_failed_sides as *const u8)
        }
        Rt::NoCaseMatches => make("rt_no_case_matches", vec![], spec(&[I64], None, true), r::rt_no_case_matches as *const u8),
        _ => return None,
    })
}

fn numbers_and_calls(rt: Rt) -> Option<RtFn> {
    Some(match rt {
        Rt::PowInt => make("rt_pow_int", vec![], spec(&[I64, I64], Some(I64), true), r::rt_pow_int as *const u8),
        Rt::PowDec => make("rt_pow_dec", vec![], spec(&[F64, F64], Some(F64), false), r::rt_pow_dec as *const u8),
        Rt::Round => make("rt_round", vec![], DEC_TO_INT_SITE, r::rt_round as *const u8),
        Rt::Floor => make("rt_floor", vec![], DEC_TO_INT_SITE, r::rt_floor as *const u8),
        Rt::Ceiling => make("rt_ceiling", vec![], DEC_TO_INT_SITE, r::rt_ceiling as *const u8),
        Rt::Trunc => make("rt_trunc", vec![], DEC_TO_INT_SITE, r::rt_trunc as *const u8),
        Rt::RandomInt => make("rt_random_int", vec![], spec(&[I64, I64], Some(I64), true), r::rt_random_int as *const u8),
        Rt::RandomDec => make("rt_random_dec", vec![], spec(&[], Some(F64), false), r::rt_random_dec as *const u8),
        Rt::SqrtChecked => make("rt_sqrt", vec![], spec(&[F64], Some(F64), true), r::rt_sqrt as *const u8),
        // Calls are counted inline; the runtime is called only when they go too deep.
        Rt::EnterCall => make("rt_too_deep", vec![], spec(&[], None, true), r::rt_too_deep as *const u8),
        Rt::TryBegin => make("rt_try_begin", vec![], NONE, r::rt_try_begin as *const u8),
        Rt::TryEnd => make("rt_try_end", vec![], NONE, r::rt_try_end as *const u8),
        Rt::TakeFailure => make("rt_take_failure", vec![], spec(&[], Some(I64), false), r::rt_take_failure as *const u8),
        Rt::TakeFailureSite => {
            make("rt_take_failure_site", vec![], spec(&[], Some(I64), false), r::rt_take_failure_site as *const u8)
        }
        Rt::Raise => make("rt_raise", vec![], spec(&[I64, I64], None, false), r::rt_raise as *const u8),
        _ => return None,
    })
}

fn values(rt: Rt) -> RtFn {
    match rt {
        Rt::Text(id) => make("rt_text", vec![id.into()], spec(&[], Some(I64), false), v::rt_text as *const u8),
        Rt::BoxInt => make("rt_box_int", vec![], VAL_TO_VAL, v::rt_box_int as *const u8),
        Rt::BoxDec => make("rt_box_dec", vec![], spec(&[F64], Some(I64), false), v::rt_box_dec as *const u8),
        Rt::BoxSingle => make("rt_box_single", vec![], spec(&[F32], Some(I64), false), v::rt_box_single as *const u8),
        Rt::BoxBool => make("rt_box_bool", vec![], spec(&[I8], Some(I64), false), v::rt_box_bool as *const u8),
        Rt::NothingVal => make("rt_nothing", vec![], spec(&[], Some(I64), false), v::rt_nothing as *const u8),
        Rt::UnboxInt => make("rt_unbox_int", vec![], VAL_TO_VAL, v::rt_unbox_int as *const u8),
        Rt::UnboxDec => make("rt_unbox_dec", vec![], spec(&[I64], Some(F64), false), v::rt_unbox_dec as *const u8),
        Rt::UnboxSingle => make("rt_unbox_single", vec![], spec(&[I64], Some(F32), false), v::rt_unbox_single as *const u8),
        Rt::UnboxBool => make("rt_unbox_bool", vec![], VAL_TO_BOOL, v::rt_unbox_bool as *const u8),
        Rt::ToText => make("rt_to_text", vec![], VAL_TO_VAL, v::rt_to_text as *const u8),
        Rt::Concat => make("rt_concat", vec![], TWO_TO_VAL, v::rt_concat as *const u8),
        Rt::Convert(t) => make("rt_convert", vec![t.into()], spec(&[I64], Some(I64), true), v::rt_convert as *const u8),
        Rt::IsType(t) => make("rt_is_type", vec![t.into()], VAL_TO_BOOL, v::rt_is_type as *const u8),
        Rt::IsNothing => make("rt_is_nothing", vec![], VAL_TO_BOOL, v::rt_is_nothing as *const u8),
        Rt::Equal => make("rt_equal", vec![], spec(&[I64, I64], Some(I8), false), v::rt_equal as *const u8),
        Rt::Compare(c) => make("rt_compare", vec![c as i64], spec(&[I64, I64], Some(I8), true), v::rt_compare as *const u8),
        Rt::Contains => make("rt_contains", vec![], spec(&[I64, I64], Some(I8), true), v::rt_contains as *const u8),
        Rt::MakeList => with_array(make("rt_make_list", vec![], spec(&[], Some(I64), false), v::rt_make_list as *const u8)),
        Rt::MakeSet => with_array(make("rt_make_set", vec![], spec(&[], Some(I64), false), v::rt_make_set as *const u8)),
        Rt::MakeMap => with_array(make("rt_make_map", vec![], spec(&[], Some(I64), false), v::rt_make_map as *const u8)),
        Rt::MakeRecord(s) => {
            with_array(make("rt_make_record", vec![s.into()], spec(&[], Some(I64), false), v::rt_make_record as *const u8))
        }
        Rt::MakeRecordRaw(s, kinds) => {
            let consts = vec![s.into(), kinds as i64];
            with_array(make("rt_make_record_raw", consts, spec(&[], Some(I64), false), v::rt_make_record_raw as *const u8))
        }
        Rt::PathAs(t) => with_array(path_as(t)),
        Rt::PathRecord(kinds, changed) => {
            let consts = vec![kinds as i64, i64::from(changed)];
            with_array(make("rt_path_record", consts, spec(&[I64], Some(I64), true), rec::rt_path_record as *const u8))
        }
        Rt::FieldAt(pos) => make("rt_field_at", vec![pos.into()], VAL_TO_VAL, rec::rt_field_at as *const u8),
        Rt::RecordsView(kinds, changed) => {
            let consts = vec![kinds as i64, i64::from(changed)];
            make("rt_records_view", consts, spec(&[I64, I64, I64], Some(I64), false), rec::rt_records_view as *const u8)
        }
        Rt::Item => make("rt_item", vec![], spec(&[I64, I64], Some(I64), true), v::rt_item as *const u8),
        Rt::ItemInt => make("rt_item_int", vec![], spec(&[I64, I64], Some(I64), true), v::rt_item_int as *const u8),
        Rt::ItemIntAs(t) => item_as(t),
        Rt::Field(id, pos) => make("rt_field", field_consts(id, pos), spec(&[I64], Some(I64), true), v::rt_field as *const u8),
        Rt::FieldRef(id, pos) => make("rt_field_ref", field_consts(id, pos), spec(&[I64], Some(I64), true), v::rt_field_ref as *const u8),
        Rt::FieldAs(id, pos, t) => field_as(field_consts(id, pos), t),
        Rt::RecordIs(id, opts) => {
            make("rt_record_is", vec![id.into(), i64::from(opts)], VAL_TO_BOOL, v::rt_record_is as *const u8)
        }
        Rt::Update(op) => with_array(make("rt_update", vec![op as i64], spec(&[I64, I64], None, true), p::rt_update as *const u8)),
        Rt::UpdateAs(op, t) => with_array(update_as(op, t)),
        Rt::Builtin(id, mask) => {
            with_array(make("rt_builtin", vec![id.into(), mask.into()], spec(&[], Some(I64), true), v::rt_builtin as *const u8))
        }
        Rt::Gpu(id, mask) => {
            with_array(make("rt_gpu", vec![id.into(), mask.into()], spec(&[], Some(I64), true), super::runtime_gpu::rt_gpu as *const u8))
        }
        Rt::Iter => make("rt_iter", vec![], spec(&[I64], Some(I64), true), v::rt_iter as *const u8),
        Rt::Len => make("rt_len", vec![], VAL_TO_VAL, v::rt_len as *const u8),
        Rt::ItemAt => make("rt_item_at", vec![], TWO_TO_VAL, v::rt_item_at as *const u8),
        Rt::PairKey => make("rt_pair_key", vec![], TWO_TO_VAL, v::rt_pair_key as *const u8),
        Rt::PairValue => make("rt_pair_value", vec![], TWO_TO_VAL, v::rt_pair_value as *const u8),
        // Handled by the other tables.
        _ => make("rt_newline", vec![], NONE, r::rt_newline as *const u8),
    }
}

fn path_as(t: MTy) -> RtFn {
    match t {
        MTy::Int => make("rt_path_int", vec![], spec(&[I64], Some(I64), true), p::rt_path_int as *const u8),
        MTy::Dec => make("rt_path_dec", vec![], spec(&[I64], Some(F64), true), p::rt_path_dec as *const u8),
        MTy::Bool => make("rt_path_bool", vec![], spec(&[I64], Some(I8), true), p::rt_path_bool as *const u8),
        // Lowering reads and writes a Single boxed, never through these.
        MTy::Val | MTy::Single => make("rt_path", vec![], spec(&[I64], Some(I64), true), p::rt_path as *const u8),
    }
}

fn field_consts(id: u32, position: Option<u32>) -> Vec<i64> {
    vec![id.into(), position.map_or(-1, i64::from)]
}

fn item_as(t: MTy) -> RtFn {
    match t {
        MTy::Int => make("rt_item_int_int", vec![], spec(&[I64, I64], Some(I64), true), v::rt_item_int_int as *const u8),
        MTy::Dec => make("rt_item_int_dec", vec![], spec(&[I64, I64], Some(F64), true), v::rt_item_int_dec as *const u8),
        MTy::Bool => make("rt_item_int_bool", vec![], spec(&[I64, I64], Some(I8), true), v::rt_item_int_bool as *const u8),
        // Lowering reads and writes a Single boxed, never through these.
        MTy::Val | MTy::Single => make("rt_item_int", vec![], spec(&[I64, I64], Some(I64), true), v::rt_item_int as *const u8),
    }
}

fn field_as(consts: Vec<i64>, t: MTy) -> RtFn {
    match t {
        MTy::Int => make("rt_field_int", consts, spec(&[I64], Some(I64), true), v::rt_field_int as *const u8),
        MTy::Dec => make("rt_field_dec", consts, spec(&[I64], Some(F64), true), v::rt_field_dec as *const u8),
        MTy::Bool => make("rt_field_bool", consts, spec(&[I64], Some(I8), true), v::rt_field_bool as *const u8),
        // Lowering reads and writes a Single boxed, never through these.
        MTy::Val | MTy::Single => make("rt_field", consts, spec(&[I64], Some(I64), true), v::rt_field as *const u8),
    }
}

fn update_as(op: UpdateOp, t: MTy) -> RtFn {
    let consts = vec![op as i64];
    match t {
        MTy::Int => make("rt_update_int", consts, spec(&[I64, I64], None, true), p::rt_update_int as *const u8),
        MTy::Dec => make("rt_update_dec", consts, spec(&[I64, F64], None, true), p::rt_update_dec as *const u8),
        MTy::Bool => make("rt_update_bool", consts, spec(&[I64, I8], None, true), p::rt_update_bool as *const u8),
        // Lowering reads and writes a Single boxed, never through these.
        MTy::Val | MTy::Single => make("rt_update", consts, spec(&[I64, I64], None, true), p::rt_update as *const u8),
    }
}

/// One of every runtime function (the constants don't matter), for declaring them.
pub(super) fn all() -> Vec<RtFn> {
    let rts = [
        Rt::WriteText(0),
        Rt::WriteInt,
        Rt::WriteDec,
        Rt::WriteBool,
        Rt::WriteVal,
        Rt::Newline,
        Rt::Fail(FailKind::TooBig),
        Rt::FailNoValue(0),
        Rt::FailValue,
        Rt::CheckFailed(0),
        Rt::CheckFailedSides(0),
        Rt::NoCaseMatches,
        Rt::PowInt,
        Rt::PowDec,
        Rt::Round,
        Rt::Floor,
        Rt::Ceiling,
        Rt::Trunc,
        Rt::RandomInt,
        Rt::RandomDec,
        Rt::SqrtChecked,
        Rt::EnterCall,
        Rt::TryBegin,
        Rt::TryEnd,
        Rt::TakeFailure,
        Rt::TakeFailureSite,
        Rt::Raise,
        Rt::Text(0),
        Rt::BoxInt,
        Rt::BoxDec,
        Rt::BoxSingle,
        Rt::BoxBool,
        Rt::NothingVal,
        Rt::UnboxInt,
        Rt::UnboxDec,
        Rt::UnboxSingle,
        Rt::UnboxBool,
        Rt::ToText,
        Rt::Concat,
        Rt::Convert(0),
        Rt::IsType(0),
        Rt::IsNothing,
        Rt::Equal,
        Rt::Compare(Cmp::Eq),
        Rt::Contains,
        Rt::MakeList,
        Rt::MakeSet,
        Rt::MakeMap,
        Rt::MakeRecord(0),
        Rt::MakeRecordRaw(0, 0),
        Rt::PathAs(MTy::Int),
        Rt::PathAs(MTy::Dec),
        Rt::PathAs(MTy::Bool),
        Rt::PathAs(MTy::Val),
        Rt::PathRecord(0, false),
        Rt::FieldAt(0),
        Rt::RecordsView(0, false),
        Rt::Item,
        Rt::ItemInt,
        Rt::ItemIntAs(MTy::Int),
        Rt::ItemIntAs(MTy::Dec),
        Rt::ItemIntAs(MTy::Bool),
        Rt::Field(0, None),
        Rt::FieldRef(0, None),
        Rt::FieldAs(0, None, MTy::Int),
        Rt::FieldAs(0, None, MTy::Dec),
        Rt::FieldAs(0, None, MTy::Bool),
        Rt::RecordIs(0, false),
        Rt::Update(UpdateOp::Set),
        Rt::UpdateAs(UpdateOp::Set, MTy::Int),
        Rt::UpdateAs(UpdateOp::Set, MTy::Dec),
        Rt::UpdateAs(UpdateOp::Set, MTy::Bool),
        Rt::Builtin(0, 0),
        Rt::Gpu(0, 0),
        Rt::Iter,
        Rt::Len,
        Rt::ItemAt,
        Rt::PairKey,
        Rt::PairValue,
    ];
    rts.into_iter().map(rt_fn).collect()
}

/// Copying and releasing values (used by code generation itself).
/// Every runtime function, once each, in a fixed order. Programs `huco build`
/// makes call the runtime through a table in this order, filled when they start.
pub(super) fn table() -> Vec<RtFn> {
    let mut seen = std::collections::HashSet::new();
    all().into_iter().chain(ownership()).chain(built_only()).filter(|f| seen.insert(f.name)).collect()
}

/// Runtime functions only built programs call. They pass a phrase's call site
/// in a register, where the JIT keeps it in `CALL_SITES`.
fn built_only() -> [RtFn; 1] {
    [make("rt_fail_text", vec![], spec(&[I64], None, true), r::rt_fail_text as *const u8)]
}

pub(super) fn ownership() -> [RtFn; 2] {
    [
        make("rt_clone", vec![], VAL_TO_VAL, v::rt_clone as *const u8),
        make("rt_drop", vec![], spec(&[I64], None, false), v::rt_drop as *const u8),
    ]
}
