//! Embedded language services. Keep constructor state in private strings for snapshots.
use super::*;
use BuiltinId::*;
use ibex_intl::language;
const TAG: &str = "\0@intl_locale";
const KEY: &str = "\0@intl_collation";

pub(super) fn install(vm: &mut Vm, intl: usize) -> Result<(), OutOfMemory> {
    let locale = [
        ("toString", IntlLocaleString),
        ("maximize", IntlMaximize),
        ("minimize", IntlMinimize),
        ("getWeekInfo", IntlWeekInfo),
    ];
    for (name, id, methods) in [
        ("Locale", IntlLocaleCtor, locale.as_slice()),
        (
            "Collator",
            IntlCollatorCtor,
            &[("compare", IntlCompare)][..],
        ),
    ] {
        let proto = alloc_object_with_proto(vm, vm.roots.intrinsics.object_proto, 6)?;
        let p = vm.push_root(Value::from_object(proto));
        for &(method, mid) in methods {
            def_method(vm, vm.root_at(p).as_ptr().unwrap(), method, mid)?
        }
        let ctor = alloc_native_fn(vm, id as u32, name, 0)?;
        let c = vm.push_root(Value::from_object(ctor));
        def_val(vm, ctor, "prototype", vm.root_at(p))?;
        def_val(
            vm,
            vm.root_at(p).as_ptr().unwrap(),
            "constructor",
            vm.root_at(c),
        )?;
        def_val(vm, vm.root_at(intl).as_ptr().unwrap(), name, vm.root_at(c))?;
        vm.pop_roots(p);
    }
    Ok(())
}

pub(super) fn freeze(vm: &mut Vm, intl: Value) {
    for name in ["Locale", "Collator"] {
        let k = vm.roots.atoms.intern(name);
        let ctor = get_prop_by_atom(vm, intl, k);
        if !ctor.is_object() {
            continue;
        }
        let proto = get_prop_by_atom(vm, ctor, vm.wk.prototype);
        for v in [ctor, proto] {
            if let Some(p) = v.as_ptr().filter(|_| v.is_object()) {
                crate::object::freeze_intrinsic(vm, p)
            }
        }
    }
}

fn spec(vm: &mut Vm, this: Value, key: &str) -> Result<String, Value> {
    let atom = vm.roots.atoms.intern_internal(key);
    let v = get_prop_by_atom(vm, this, atom);
    if !v.is_string() {
        return Err(vm.make_type_error("Invalid Intl receiver"));
    }
    Ok(vm.format_value(v))
}

fn object(
    vm: &mut Vm,
    name: &str,
    fill: impl FnOnce(&mut Vm, usize, usize) -> Result<(), Value>,
) -> Result<Value, Value> {
    let proto = lookup_intl_proto(vm, name);
    let p = vm.push_root(Value::from_object(proto));
    let result = (|| {
        let ptr = alloc_object_with_proto(vm, proto, 6)
            .map_err(|_| vm.make_range_error("Out of memory"))?;
        let r = vm.push_root(Value::from_object(ptr));
        fill(vm, r, p)?;
        Ok(vm.root_at(r))
    })();
    vm.pop_roots(p);
    result
}

fn option(vm: &mut Vm, opts: Value, key: &str, allowed: &[&str]) -> Result<String, Value> {
    let v = opt_str_prop(vm, opts, key).unwrap_or_else(|| allowed[0].into());
    if !allowed.contains(&v.as_str()) {
        return Err(vm.make_range_error("Invalid collator option"));
    }
    Ok(v)
}

fn collator(vm: &mut Vm, args: &[Value]) -> Result<Value, Value> {
    let tags = extract_locale_list(vm, args.first().copied())?;
    let (_, tag) = ibex_intl::resolve_locale(&tags, &vm.host_env.default_locale)
        .map_err(|e| vm.make_range_error(&e))?;
    let opts = args.get(1).copied().unwrap_or(Value::UNDEFINED);
    option(vm, opts, "usage", &["sort", "search"])?;
    let sensitivity = option(
        vm,
        opts,
        "sensitivity",
        &["variant", "accent", "case", "base"],
    )?;
    let first = option(vm, opts, "caseFirst", &["false", "lower", "upper"])?;
    let numeric = opt_bool_prop(vm, opts, "numeric").unwrap_or(false);
    let ignore = opt_bool_prop(vm, opts, "ignorePunctuation").unwrap_or(false);
    let key = format!("{tag}|{sensitivity}|{numeric}|{first}|{ignore}");
    object(vm, "Collator", |vm, r, p| {
        put_str_prop(vm, r, KEY, &key)?;
        attach_bound_format(vm, r, p, IntlCompare)
    })
}

fn week(vm: &mut Vm, tag: &str) -> Result<Value, Value> {
    let (first, days) = language::week(tag).map_err(|e| vm.make_range_error(&e))?;
    let ptr = alloc_object_with_proto(vm, vm.roots.intrinsics.object_proto, 3)
        .map_err(|_| vm.make_range_error("Out of memory"))?;
    let r = vm.push_root(Value::from_object(ptr));
    let result = (|| {
        let arr = alloc_array(vm, 7, ibex_heap::ElementsKind::PackedValues)
            .map_err(|_| vm.make_range_error("Out of memory"))?;
        let a = vm.push_root(Value::from_object(arr));
        for day in days {
            array_push(
                vm,
                vm.root_at(a).as_ptr().unwrap(),
                Value::from_f64(day.into()),
            )
            .map_err(|_| vm.make_range_error("Out of memory"))?;
        }
        for (name, v) in [
            ("firstDay", Value::from_f64(first.into())),
            ("weekend", vm.root_at(a)),
        ] {
            let val = if name == "weekend" { vm.root_at(a) } else { v };
            def_val(vm, vm.root_at(r).as_ptr().unwrap(), name, val)
                .map_err(|_| vm.make_range_error("Out of memory"))?;
        }
        Ok(vm.root_at(r))
    })();
    vm.pop_roots(r);
    result
}

pub(super) fn dispatch(
    vm: &mut Vm,
    id: BuiltinId,
    this: Value,
    args: &[Value],
) -> Result<Value, Value> {
    match id {
        IntlCollatorCtor => return collator(vm, args),
        IntlCompare => {
            let key = spec(vm, this, KEY)?;
            let units = |vm: &mut Vm, i: usize| {
                crate::string_es2024::value_to_utf16_units(
                    vm,
                    args.get(i).copied().unwrap_or(Value::UNDEFINED),
                )
            };
            let a = units(vm, 0)?;
            let b = units(vm, 1)?;
            // Reuse the last collator across comparisons without retaining guest objects.
            if vm
                .intl_state
                .collation
                .as_ref()
                .is_none_or(|(old, _)| old != &key)
            {
                let collator = language::collator(&key).map_err(|e| vm.make_range_error(&e))?;
                vm.intl_state.collation = Some((key, collator));
            }
            let cmp = vm
                .intl_state
                .collation
                .as_ref()
                .unwrap()
                .1
                .compare_utf16(&a, &b) as i8;
            return Ok(Value::from_f64(cmp.into()));
        }
        _ => {}
    }
    let tag = if matches!(id, IntlLocaleCtor) {
        let v = args.first().copied().unwrap_or(Value::UNDEFINED);
        if v.is_object() {
            spec(vm, v, TAG)?
        } else if v.is_string() {
            vm.format_value(v)
        } else {
            return Err(vm.make_type_error("Expected locale tag"));
        }
    } else {
        spec(vm, this, TAG)?
    };
    let transform = match id {
        IntlLocaleString => {
            return vm
                .alloc_str(&tag)
                .map(Value::from_string)
                .map_err(|_| vm.make_range_error("Out of memory"));
        }
        IntlWeekInfo => return week(vm, &tag),
        IntlMaximize => "maximize",
        IntlMinimize => "minimize",
        _ => "",
    };
    let loc = language::language(&tag, transform).map_err(|e| vm.make_range_error(&e))?;
    object(vm, "Locale", |vm, r, _| {
        put_str_prop(vm, r, TAG, &loc.to_string())?;
        put_str_prop(vm, r, "baseName", &loc.id.to_string())?;
        put_str_prop(vm, r, "language", loc.id.language.as_str())?;
        if let Some(s) = loc.id.script {
            put_str_prop(vm, r, "script", s.as_str())?
        }
        if let Some(s) = loc.id.region {
            put_str_prop(vm, r, "region", s.as_str())?
        }
        Ok(())
    })
}
