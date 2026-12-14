//! Print the last completed frame on failure, without stepping the app or using a GPU.
use egui::accesskit::Role;
use egui_kittest::{Harness, Node, kittest::NodeT};
use std::ops::{Deref, DerefMut};

pub(crate) struct TestWindow<T>(pub(crate) Harness<'static, T>);

impl<T> Deref for TestWindow<T> {
    type Target = Harness<'static, T>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<T> DerefMut for TestWindow<T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl<T> Drop for TestWindow<T> {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            return;
        }
        let root = self.root();
        let focus = root.children_recursive().find(Node::is_focused);
        eprintln!(
            "Window {:?}   Focus: {}",
            self.ctx.content_rect().size(),
            focus
                .as_ref()
                .map_or_else(|| "window (no focused control)".into(), describe)
        );
        eprintln!("AccessKit tree:");
        print_tree(root, 0);
    }
}

fn describe(node: &Node<'_>) -> String {
    let data = node.accesskit_node();
    let mut line = format!("{:?}", data.role());
    // The editor can contain megabytes of text. Keep the tree readable even then.
    for text in [data.label(), data.value()].into_iter().flatten() {
        let mut chars = text.chars();
        let snippet: String = chars.by_ref().take(100).collect();
        line.push_str(&format!(" {snippet:?}"));
        if chars.next().is_some() {
            line.push('…');
        }
    }
    if data.is_selected() == Some(true) {
        line.push_str(" selected");
    }
    if let Some(value) = data.toggled() {
        line.push_str(&format!(" toggled={value:?}"));
    }
    if data.is_disabled() {
        line.push_str(" disabled");
    }
    if data.is_hidden() {
        line.push_str(" hidden");
    }
    line
}

fn print_tree(node: Node<'_>, depth: usize) {
    // Skip anonymous layout wrappers but keep their children in reading order.
    let data = node.accesskit_node();
    let layout = matches!(data.role(), Role::GenericContainer | Role::Unknown)
        && !data.is_focused()
        && data.label().is_none()
        && data.value().is_none();
    let mut indent = depth;
    if !layout {
        let focus = if data.is_focused() { " focused" } else { "" };
        eprintln!("{:depth$}{}{focus}", "", describe(&node));
        indent += 2;
    }
    for child in node.children() {
        print_tree(child, indent);
    }
}
