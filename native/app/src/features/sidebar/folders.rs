//! The folder tree in folder mode: one root per added folder, subfolders when "Show subfolders" is
//! on, expanded per path like Electron's `expandedFolderPaths`.

use gpui_kit::{div, px, AnyElement, Context, IntoElement, ParentElement, SharedString, Styled};
use playhead_model::records::{LibraryFolder, SelectedSource, SourceType};
use playhead_model::store::FolderTreeNode;

use super::groups::GroupContext;
use super::item::SidebarItem;
use super::menus;
use super::view::Sidebar;
use crate::theme;
use crate::widgets::Icon;

struct TreeState<'a> {
    show_subfolders: bool,
    has_subfolders: bool,
    expanded: &'a [String],
    selected: Option<&'a SelectedSource>,
}

pub fn folder_items(context: &GroupContext, cx: &mut Context<Sidebar>) -> Vec<AnyElement> {
    let library = context.library.read(cx);
    let shell = library.shell();
    let show_subfolders = shell.settings.library.show_subfolders;
    let trees = library.folder_trees();
    let state = TreeState {
        show_subfolders,
        has_subfolders: show_subfolders && trees.iter().any(|tree| !tree.children.is_empty()),
        expanded: &shell.settings.session.expanded_folder_paths,
        selected: shell.selected_source.as_ref(),
    };
    shell
        .folders
        .iter()
        .map(|folder| {
            let fallback;
            let tree = match trees.iter().find(|tree| tree.path == folder.path) {
                Some(tree) => tree,
                None => {
                    fallback = FolderTreeNode {
                        path: folder.path.clone(),
                        name: folder.name.clone(),
                        track_count: folder.track_ids.len() as u64,
                        direct_track_count: 0,
                        children: Vec::new(),
                    };
                    &fallback
                }
            };
            node(folder, tree, 0, &state, context)
        })
        .collect()
}

fn node(
    folder: &LibraryFolder,
    tree: &FolderTreeNode,
    depth: usize,
    state: &TreeState,
    context: &GroupContext,
) -> AnyElement {
    let is_root = depth == 0;
    let expanded = state.expanded.contains(&tree.path);
    let active = state.selected.is_some_and(|source| {
        source.kind == SourceType::Folder
            && source.id.as_deref() == Some(folder.id.as_str())
            && source.path.as_deref().unwrap_or(&folder.path) == tree.path
    });
    let mut source = SelectedSource::new(SourceType::Folder, Some(folder.id.clone()));
    if !is_root {
        source.path = Some(tree.path.clone());
    }
    let mut item = SidebarItem::new(
        SharedString::from(format!("folder-{}", tree.path)),
        Icon::FolderOpen,
        tree.name.clone(),
    )
    .detail(tree.track_count.to_string())
    .depth(depth)
    .pill(&context.pill)
    .active(active)
    .on_click(context.select(source));
    let has_children = state.show_subfolders && !tree.children.is_empty();
    if state.has_subfolders && has_children {
        let library = context.library.clone();
        let path = tree.path.clone();
        item = item.disclosure(expanded, move |_, _, cx| {
            library.update(cx, |library, cx| {
                library.update_session(cx, |shell| {
                    let paths = &mut shell.settings.session.expanded_folder_paths;
                    if let Some(index) = paths.iter().position(|existing| *existing == path) {
                        paths.remove(index);
                    } else {
                        paths.push(path.clone());
                    }
                })
            })
        });
    }
    let row: AnyElement = if is_root {
        menus::folder_menu(item, &folder.id, context)
    } else {
        item.into_any_element()
    };
    let mut column = div().flex().flex_col().gap(px(theme::SPACE_1)).child(row);
    if has_children && expanded {
        column = column.children(
            tree.children
                .iter()
                .map(|child| node(folder, child, depth + 1, state, context)),
        );
    }
    column.into_any_element()
}
