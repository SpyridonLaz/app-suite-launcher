use suite_ui::model::human_size;

const KIB: u64 = 1024;
const MIB: u64 = KIB * 1024;
const GIB: u64 = MIB * 1024;

#[test]
fn zero_is_zero_bytes() {
    assert_eq!(human_size(0), "0 B");
}

#[test]
fn below_one_kib_is_bytes() {
    assert_eq!(human_size(1), "1 B");
    assert_eq!(human_size(1023), "1023 B");
}

#[test]
fn one_kib_is_one_kb_without_decimals() {
    assert_eq!(human_size(KIB), "1 KB");
    assert_eq!(human_size(1536), "2 KB");
    assert_eq!(human_size(100 * KIB), "100 KB");
}

#[test]
fn just_under_one_mib_stays_in_kb() {
    // ASSUMPTION: rounding to 0 decimals may print "1024 KB"; it must not switch unit early or panic.
    assert_eq!(human_size(MIB - 1), "1024 KB");
}

#[test]
fn one_mib_is_one_point_zero_mb() {
    assert_eq!(human_size(MIB), "1.0 MB");
    assert_eq!(human_size(13 * MIB + MIB / 2), "13.5 MB");
}

#[test]
fn one_gib_is_one_point_zero_gb() {
    assert_eq!(human_size(GIB), "1.0 GB");
    assert_eq!(human_size(GIB - 1), "1024.0 MB");
}

#[test]
fn u64_max_does_not_overflow() {
    assert_eq!(human_size(u64::MAX), "17179869184.0 GB");
}
