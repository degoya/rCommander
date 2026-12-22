use super::*;

const ID: &str = "0193d3a0-1111-7abc-8def-0123456789ab";

fn key(at: usize) -> ValueKey {
    ValueKey {
        file: Arc::new(FileKey {
            path: PathBuf::from(format!("/data/{at}")),
            size: 1,
            modified: None,
        }),
        version: Arc::from("1.0.0"),
        field: PluginField::new(ID, "width", None).expect("valid"),
    }
}

#[test]
fn the_least_recently_used_go_first() {
    let mut cache = ValueCache::holding(3);
    for at in 0..3 {
        cache.put(key(at), Some(Value::Integer(1)));
    }
    assert_eq!(cache.get(&key(0)), Some(Some(Value::Integer(1))), "used");
    cache.put(key(3), None);
    assert_eq!(cache.len(), 3);
    assert_eq!(cache.get(&key(1)), None, "the oldest use went");
    assert!(cache.get(&key(0)).is_some());
    assert_eq!(cache.get(&key(3)), Some(None), "known to have none");
    cache.put(key(3), Some(Value::Integer(2)));
    assert_eq!(cache.len(), 3, "replaced, not added");
    assert_eq!(cache.get(&key(3)), Some(Some(Value::Integer(2))));
    cache.clear();
    assert_eq!(cache.len(), 0);
}

#[test]
fn it_holds_a_hundred_thousand_values_at_most() {
    let mut cache = ValueCache::default();
    for at in 0..MAX_VALUES + 10 {
        cache.put(key(at), None);
    }
    assert_eq!(cache.len(), 100_000);
    assert_eq!(cache.used.len(), 100_000);
    assert_eq!(cache.get(&key(9)), None);
    assert!(cache.get(&key(10)).is_some());
}

#[test]
fn a_file_of_another_size_time_version_or_unit_is_another_value() {
    let mut cache = ValueCache::default();
    cache.put(key(0), Some(Value::Integer(1)));
    let file = |size, modified| {
        Arc::new(FileKey {
            path: PathBuf::from("/data/0"),
            size,
            modified,
        })
    };
    let others = [
        ValueKey {
            file: file(2, None),
            ..key(0)
        },
        ValueKey {
            file: file(1, Some(SystemTime::UNIX_EPOCH)),
            ..key(0)
        },
        ValueKey {
            version: Arc::from("1.0.1"),
            ..key(0)
        },
        ValueKey {
            field: PluginField::new(ID, "width", Some("cm")).expect("valid"),
            ..key(0)
        },
    ];
    for other in &others {
        assert_eq!(cache.get(other), None, "{other:?}");
    }
}
