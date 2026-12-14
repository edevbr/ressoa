fn eleven(a: i32, b: Option<i32>) -> Option<i32> {
    if a > 0 && a < 10 || a == 50 {
        // if +1, && +1, || +1
    }
    for _ in 0..a {} // +1
    while a < 0 {} // +1
    let v = b?; // +1
    match v {
        1 => {}
        2 if a > 3 => {} // arm +1, guard +1
        3 => {}          // +1
        _ => {}          // +1
    }
    Some(v)
}
