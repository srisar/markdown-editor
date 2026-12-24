use mdcore::table::columns;

#[test]
fn tables_that_fit_are_not_stretched() {
    assert_eq!(columns(&[50.0, 100.0], &[20.0, 20.0], 400.0), vec![50.0, 100.0]);
}

#[test]
fn long_columns_give_way_first() {
    // 200 to share: 20 + 30 are needed, and the other 150 follow what each column still wants.
    assert_eq!(columns(&[20.0, 330.0], &[20.0, 30.0], 200.0), vec![20.0, 180.0]);
}

#[test]
fn words_break_only_when_there_is_no_other_way() {
    assert_eq!(columns(&[300.0, 100.0], &[300.0, 100.0], 200.0), vec![150.0, 50.0]);
}

#[test]
fn empty_columns_are_safe() {
    assert_eq!(columns(&[0.0, 0.0], &[0.0, 0.0], 0.0), vec![0.0, 0.0]);
    assert_eq!(columns(&[], &[], 100.0), Vec::<f32>::new());
}
