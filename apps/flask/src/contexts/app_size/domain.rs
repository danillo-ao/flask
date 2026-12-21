//! Domínio da análise de tamanho do app (SPEC-0013). Rust puro: sem relógio, sem I/O.
use std::collections::HashMap;

/// A part of the package: name, size in bytes and children.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SizeNode {
    pub name: String,
    pub bytes: u64,
    pub children: Vec<SizeNode>,
}

impl SizeNode {
    /// Merges siblings with the same name (summing bytes, recursively) and derives `bytes`:
    /// the file's own value wins; without one it is the sum of the children (CA-01..03).
    pub fn new(name: String, value: Option<u64>, children: Vec<SizeNode>) -> Self {
        let mut children = merge_siblings(children);
        children.sort_by_key(|c| std::cmp::Reverse(c.bytes)); // the tree reads largest first
        let bytes = value.unwrap_or_else(|| children.iter().map(|c| c.bytes).sum());
        Self { name, bytes, children }
    }

    pub fn count(&self) -> usize {
        1 + self.children.iter().map(SizeNode::count).sum::<usize>()
    }

    /// The node at a path of names below this one.
    pub fn at(&self, path: &[String]) -> Option<&SizeNode> {
        path.iter().try_fold(self, |n, name| n.children.iter().find(|c| &c.name == name))
    }
}

fn merge_siblings(children: Vec<SizeNode>) -> Vec<SizeNode> {
    let mut out: Vec<SizeNode> = Vec::with_capacity(children.len());
    let mut index: HashMap<String, usize> = HashMap::new();
    for c in children {
        match index.get(&c.name) {
            Some(&i) => {
                let twin = &mut out[i];
                twin.bytes += c.bytes;
                let grand = std::mem::take(&mut twin.children).into_iter().chain(c.children).collect();
                twin.children = merge_siblings(grand);
            }
            None => {
                index.insert(c.name.clone(), out.len());
                out.push(c);
            }
        }
    }
    out
}

/// One package read from a `--analyze-size` file. `kind` is the file's `type`, or `desconhecido`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SizeAnalysis {
    pub file_name: String,
    pub kind: String,
    pub root: SizeNode,
}

pub const UNKNOWN_KIND: &str = "desconhecido";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DiffStatus {
    Added,
    Removed,
    Grown,
    Shrunk,
    Unchanged,
}

/// Node of a `SizeDiff`: the union of both trees, matched by path of names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiffNode {
    pub name: String,
    pub old_bytes: u64,
    pub new_bytes: u64,
    pub delta: i64,
    pub status: DiffStatus,
    pub children: Vec<DiffNode>,
}

impl DiffNode {
    /// Keeps the nodes `keep` accepts and their ancestors; `None` when nothing below matches (CA-09).
    pub fn filter(&self, keep: &dyn Fn(&DiffNode) -> bool) -> Option<DiffNode> {
        let children: Vec<DiffNode> = self.children.iter().filter_map(|c| c.filter(keep)).collect();
        (keep(self) || !children.is_empty()).then(|| DiffNode { children, ..self.clone() })
    }

    pub fn at(&self, path: &[String]) -> Option<&DiffNode> {
        path.iter().try_fold(self, |n, name| n.children.iter().find(|c| &c.name == name))
    }
}

/// `SizeDiffer`: compares `old` and `new` node by node.
pub fn diff(old: &SizeNode, new: &SizeNode) -> DiffNode {
    node_diff(&old.name.clone(), Some(old), Some(new))
}

fn node_diff(name: &str, old: Option<&SizeNode>, new: Option<&SizeNode>) -> DiffNode {
    let (old_bytes, new_bytes) = (old.map_or(0, |n| n.bytes), new.map_or(0, |n| n.bytes));
    let status = match (old, new) {
        (None, _) => DiffStatus::Added,
        (_, None) => DiffStatus::Removed,
        _ if new_bytes > old_bytes => DiffStatus::Grown,
        _ if new_bytes < old_bytes => DiffStatus::Shrunk,
        _ => DiffStatus::Unchanged,
    };
    let empty: &[SizeNode] = &[];
    let old_children = old.map_or(empty, |n| &n.children);
    let new_children = new.map_or(empty, |n| &n.children);
    let by_name: HashMap<&str, &SizeNode> = new_children.iter().map(|c| (c.name.as_str(), c)).collect();
    let mut children: Vec<DiffNode> =
        old_children.iter().map(|o| node_diff(&o.name, Some(o), by_name.get(o.name.as_str()).copied())).collect();
    let in_old: std::collections::HashSet<&str> = old_children.iter().map(|c| c.name.as_str()).collect();
    children.extend(
        new_children.iter().filter(|n| !in_old.contains(n.name.as_str())).map(|n| node_diff(&n.name, None, Some(n))),
    );
    children.sort_by_key(|c| std::cmp::Reverse(c.delta.unsigned_abs())); // largest change first
    DiffNode {
        name: name.to_string(),
        old_bytes,
        new_bytes,
        delta: new_bytes as i64 - old_bytes as i64,
        status,
        children,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaf(name: &str, bytes: u64) -> SizeNode {
        SizeNode::new(name.into(), Some(bytes), vec![])
    }

    fn root(children: Vec<SizeNode>) -> SizeNode {
        SizeNode::new("root".into(), None, children)
    }

    #[test]
    fn spec_0013_ca_01_parent_without_value_is_the_sum_of_children() {
        assert_eq!(root(vec![leaf("a", 10), leaf("b", 5)]).bytes, 15);
    }

    #[test]
    fn spec_0013_ca_02_own_value_wins_over_the_children_sum() {
        let n = SizeNode::new("p".into(), Some(100), vec![leaf("a", 50), leaf("b", 30)]);
        assert_eq!(n.bytes, 100);
    }

    #[test]
    fn spec_0013_ca_03_repeated_siblings_merge_summing_bytes() {
        let r = root(vec![leaf("x", 3), leaf("x", 4)]);
        assert_eq!(r.children, [leaf("x", 7)]);
    }

    #[test]
    fn spec_0013_ca_05_grown_node_has_positive_delta() {
        let d = diff(&root(vec![leaf("a", 10)]), &root(vec![leaf("a", 12)]));
        let a = &d.children[0];
        assert_eq!((a.delta, a.status), (2, DiffStatus::Grown));
    }

    #[test]
    fn spec_0013_ca_06_node_only_in_old_is_removed() {
        let d = diff(&root(vec![leaf("a", 1), leaf("b", 4)]), &root(vec![leaf("a", 1)]));
        let b = d.at(&["b".into()]).unwrap();
        assert_eq!((b.status, b.new_bytes, b.old_bytes), (DiffStatus::Removed, 0, 4));
    }

    #[test]
    fn spec_0013_ca_07_node_only_in_new_is_added() {
        let d = diff(&root(vec![leaf("a", 1)]), &root(vec![leaf("a", 1), leaf("c", 9)]));
        let c = d.at(&["c".into()]).unwrap();
        assert_eq!((c.status, c.old_bytes, c.new_bytes), (DiffStatus::Added, 0, 9));
    }

    #[test]
    fn spec_0013_ca_09_only_changes_drops_unchanged_branches_without_changed_descendants() {
        let old = root(vec![
            SizeNode::new("lib".into(), None, vec![leaf("x", 1), leaf("y", 2)]),
            SizeNode::new("same".into(), None, vec![leaf("z", 3)]),
            SizeNode::new("moved".into(), Some(10), vec![leaf("in", 4)]),
        ]);
        let new = root(vec![
            SizeNode::new("lib".into(), None, vec![leaf("x", 1), leaf("y", 5)]),
            SizeNode::new("same".into(), None, vec![leaf("z", 3)]),
            SizeNode::new("moved".into(), Some(10), vec![leaf("in", 6)]),
        ]);
        let changed = diff(&old, &new).filter(&|n| n.status != DiffStatus::Unchanged).unwrap();
        let names: Vec<&str> = changed.children.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["lib", "moved"]); // `moved` is unchanged but has a changed child
        assert_eq!(changed.children[0].children.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["y"]);
    }

    #[test]
    fn spec_0013_nfr_diff_of_two_hundred_thousand_nodes_under_a_second() {
        let make = |bump: u64| {
            root(
                (0..400)
                    .map(|i| {
                        SizeNode::new(
                            format!("lib{i}"),
                            None,
                            (0..500).map(|j| leaf(&format!("c{j}"), j + bump * (j % 2))).collect(),
                        )
                    })
                    .collect(),
            )
        };
        let (old, new) = (make(0), make(1));
        let start = std::time::Instant::now();
        let d = diff(&old, &new);
        assert_eq!(d.delta, 400 * 250);
        assert!(start.elapsed().as_millis() < 1000, "{:?}", start.elapsed());
    }
}
