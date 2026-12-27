//! A small database written to a graph, read back as files, and rebuilt from it.

use anyhow::{Context, Result};
use googletest::prelude::*;
use graph::{Grove, export, import, is_old_layout, plan, read, rows, write};
use sea_orm::{ConnectionTrait, DatabaseConnection};
use upheap_testing::ensure_no_problems;

fn new_graph() -> Result<(tempfile::TempDir, Grove)> {
    let folder = upheap_testing::new_graph()?;
    let grove = Grove::new(grove_testing::program("grove"), folder.path());
    Ok((folder, grove))
}

/// Writes the database on top of the graph as it is.
async fn write_now(grove: &Grove, db: &DatabaseConnection) -> Result<usize> {
    Ok(write(grove, db, &read(grove)?).await?)
}

const DOCUMENT_ONE: &str = "# Design\n\nFirst version.\n";
const DOCUMENT_TWO: &str = "# Design\n\nSecond version, with more.\n\n- a list\n";

/// A team with a person in it, a heap with a context and a child heap, two items of one title (one with steps, a
/// question, a tag and a comment), and a document of two versions with a comment on the second.
async fn small_database() -> Result<DatabaseConnection> {
    let db = store::open().await?;
    let statements = [
        "INSERT INTO users (id, email, display_name, created_at, version, item_opening) VALUES ('u1', 'ada@example.com', 'Ada', 1000, 1, 'sheet')",
        "INSERT INTO teams (id, slug, name, created_at, version) VALUES ('t1', 'ada', 'Ada', 1000, 1)",
        "INSERT INTO team_members (team_id, user_id, joined_at) VALUES ('t1', 'u1', 1000)",
        "INSERT INTO heaps (id, team_id, slug, name, need_weight, age_weight, deadline_weight, value_weight, tags_weight, context, agents_prepare, created_at, version) VALUES ('h1', 't1', 'personal', 'Personal', 1, 2, 3, 4, 5, 'What belongs here.\n\nIn two paragraphs.\n', 1, 2000, 1)",
        "INSERT INTO heaps (id, team_id, slug, name, need_weight, age_weight, deadline_weight, value_weight, tags_weight, agents_prepare, created_at, parent_id, version) VALUES ('h2', 't1', 'sub', 'Sub heap', 1, 1, 1, 1, 1, 0, 2100, 'h1', 1)",
        "INSERT INTO heap_priorities (user_id, heap_id, priority, updated_at) VALUES ('u1', 'h1', 3, 2000)",
        "INSERT INTO tags (id, heap_id, name, name_key, color, created_at, version) VALUES ('g1', 'h1', 'Urgent', 'urgent', 'red', 2000, 1)",
        "INSERT INTO items (id, heap_id, key, title, description, state, kind, stage, need, effort, due_at, due_firm, placement, created_at, made_in_split, version) VALUES ('i1', 'h1', 'ADA-1', 'Same title', 'The description.\n', 'open', 'task', 'defined', 'soon', 'm', 5000, 1, 1.5, 3000, 0, 1)",
        "INSERT INTO items (id, heap_id, key, title, state, kind, stage, need, created_at, made_in_split, version) VALUES ('i2', 'h1', 'ADA-2', 'Same title', 'open', 'note', 'as_written', 'soon', 3100, 0, 1)",
        "INSERT INTO item_steps (id, item_id, number, position, title, context, state, created_at, version) VALUES ('s1', 'i1', 1, 0, 'Measure the door', 'With a tape', 'open', 3000, 1)",
        "INSERT INTO item_steps (id, item_id, number, position, title, state, created_at, version) VALUES ('s2', 'i1', 2, 1, 'Cut it', 'open', 3000, 1)",
        "INSERT INTO item_questions (id, item_id, number, kind, text, choices, many, state, asked_at, reply_changed, version) VALUES ('q1', 'i1', 1, 'choice', 'Which door?', '[\"front\",\"back\"]', 0, 'open', 3200, 0, 1)",
        "INSERT INTO item_comments (id, item_id, number, body, created_by, created_at) VALUES ('c1', 'i1', 1, 'A comment', 'u1', 3300)",
        "INSERT INTO item_tags (item_id, tag_id, added_at) VALUES ('i1', 'g1', 3400)",
        "INSERT INTO item_documents (id, item_id, number) VALUES ('d1', 'i1', 1)",
        "INSERT INTO item_turns (id, item_id, reach, goal, source, opened_at) VALUES ('w1', 'i1', 'one', 'done', 'sent', 3500)",
        "INSERT INTO item_runs (id, item_id, turn_id, user_id, started_at, heard_at, from_stage) VALUES ('r1', 'i1', 'w1', 'u1', 3500, 3500, 'defined')",
        "INSERT INTO heap_suggestions (id, heap_id, run_id, in_review, created_by, created_at, why, context, base_context, links) VALUES ('x1', 'h1', 'r1', 0, 'u1', 3600, 'It moved', 'What belongs here.\n\nNow in three.\n\nParagraphs.', 'What belongs here.', '[{\"name\":\"Docs\",\"url\":\"https://docs.example/\"}]')",
        "INSERT INTO heap_suggestions (id, heap_id, run_id, in_review, created_by, created_at, why, context, ended_at, outcome, because) VALUES ('x2', 'h1', 'r1', 1, 'u1', 3700, 'Learned', 'Other', 3800, 'dismissed', 'No')",
    ];
    for statement in statements {
        db.execute_unprepared(statement)
            .await
            .with_context(|| statement.to_owned())?;
    }
    for (id, number, source) in [("v1", 1, DOCUMENT_ONE), ("v2", 2, DOCUMENT_TWO)] {
        let insert = format!(
            "INSERT INTO document_versions (id, document_id, number, title, source, created_by, created_at) VALUES ('{id}', 'd1', {number}, 'Design', '{}', 'u1', 4000)",
            source.replace('\'', "''")
        );
        db.execute_unprepared(&insert).await?;
        for block in domain::document::split_blocks(source)? {
            let insert = format!(
                "INSERT INTO document_blocks (version_id, place, kind, start_offset, end_offset, key) VALUES ('{id}', {}, '{}', {}, {}, '{}')",
                block.place,
                block.kind.code(),
                block.start,
                block.end,
                block.key
            );
            db.execute_unprepared(&insert).await?;
        }
    }
    let comment = "INSERT INTO document_comments (id, document_id, number, version_id, block_key, body, created_by, created_at) VALUES ('dc1', 'd1', 1, 'v2', NULL, 'Looks right', 'u1', 4100)";
    db.execute_unprepared(comment).await?;
    Ok(db)
}

#[gtest]
#[tokio::test]
async fn a_database_written_to_a_graph_is_rebuilt_from_it() -> Result<()> {
    // Arrange
    let db = small_database().await?;
    let (folder, grove) = new_graph()?;

    // Act
    let applied = write_now(&grove, &db).await?;
    let rebuilt = store::open().await?;
    import(&grove, &rebuilt).await?;

    // Assert
    expect_that!(applied, gt(0));
    expect_that!(rows(&rebuilt).await?, eq(&rows(&db).await?));
    ensure_no_problems(folder.path())?;
    expect_that!(write_now(&grove, &db).await?, eq(0));
    drop(folder);
    Ok(())
}

const PNG: &str = "89504E470D0A1A0A0000FF00";
const SHA_ONE: &str = "1111111111111111111111111111111111111111111111111111111111111111";
const SHA_TWO: &str = "2222222222222222222222222222222222222222222222222222222222222222";

/// The small database with an image on the item that has a document and a JPEG on the one that has none.
async fn database_with_images() -> Result<DatabaseConnection> {
    let db = small_database().await?;
    for (id, item, sha, content_type, bytes) in [
        ("m1", "i1", SHA_ONE, "image/png", PNG),
        ("m2", "i2", SHA_TWO, "image/jpeg", "FFD8FF00"),
    ] {
        let insert = format!(
            "INSERT INTO document_images (id, item_id, sha256, content_type, bytes, created_at) VALUES ('{id}', '{item}', '{sha}', '{content_type}', X'{bytes}', 4200)"
        );
        db.execute_unprepared(&insert).await?;
    }
    Ok(db)
}

#[gtest]
#[tokio::test]
async fn an_item_with_an_image_is_written_read_back_and_compared_bytes_included() -> Result<()> {
    // Arrange
    let db = database_with_images().await?;
    let (folder, grove) = new_graph()?;

    // Act
    write_now(&grove, &db).await?;
    let rebuilt = store::open().await?;
    import(&grove, &rebuilt).await?;

    // Assert: the image is a file of its own, the same bytes as the row's.
    let root = folder.path();
    let png: Vec<u8> = (0..PNG.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&PNG[at..at + 2], 16))
        .collect::<Result<_, _>>()?;
    expect_that!(
        std::fs::read(root.join(format!("Personal/Documents/ADA-1/Images/{SHA_ONE}.png")))?,
        eq(&png)
    );
    expect_that!(
        root.join(format!("Personal/Documents/ADA-2/Images/{SHA_TWO}.jpg"))
            .exists(),
        eq(true)
    );
    expect_that!(rows(&rebuilt).await?, eq(&rows(&db).await?));
    expect_that!(count(&rebuilt, "document_images").await?, eq(2));
    ensure_no_problems(folder.path())?;
    // An image is written once: the next write finds it there and has nothing to do.
    expect_that!(write_now(&grove, &db).await?, eq(0));
    // The records carry no bytes: they stay in the files, and the rebuilt rows above held them.
    let images: Vec<_> = read(&grove)?
        .into_iter()
        .filter(|record| record.kind.as_deref() == Some("upheap_document_image"))
        .filter_map(|record| record.blob.map(|blob| (record.name, blob.extension)))
        .collect();
    expect_that!(
        images,
        elements_are![
            eq(&(SHA_ONE.to_owned(), "png".to_owned())),
            eq(&(SHA_TWO.to_owned(), "jpg".to_owned()))
        ]
    );
    expect_that!(
        std::fs::read(root.join(format!("Personal/Documents/ADA-2/Images/{SHA_TWO}.jpg")))?,
        eq(&vec![0xFF, 0xD8, 0xFF, 0x00])
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_removed_image_deletes_its_file_and_a_graph_without_the_images_folder_still_imports() -> Result<()> {
    let db = database_with_images().await?;
    let (folder, grove) = new_graph()?;
    write_now(&grove, &db).await?;
    db.execute_unprepared("DELETE FROM document_images WHERE id = 'm2'")
        .await?;

    write_now(&grove, &db).await?;

    let images = folder.path().join("Personal/Documents/ADA-1/Images");
    expect_that!(
        folder
            .path()
            .join(format!("Personal/Documents/ADA-2/Images/{SHA_TWO}.jpg"))
            .exists(),
        eq(false)
    );
    std::fs::remove_dir_all(images)?;
    let rebuilt = store::open().await?;
    import(&grove, &rebuilt).await?;
    expect_that!(rows(&rebuilt).await?, eq(&rows(&small_database().await?).await?));
    Ok(())
}

/// The small database, and a new graph it was written to.
async fn written_to_a_graph() -> Result<(store::DatabaseConnection, tempfile::TempDir, Grove)> {
    let db = small_database().await?;
    let (folder, grove) = new_graph()?;
    write_now(&grove, &db).await?;
    Ok((db, folder, grove))
}

#[gtest]
#[tokio::test]
async fn the_graph_is_files_a_person_can_read() -> Result<()> {
    let (_, folder, _) = written_to_a_graph().await?;

    let root = folder.path();
    let item = std::fs::read_to_string(root.join("Personal/Same title.md"))?;
    expect_that!(item.starts_with("+++\ntype = \"upheap_task\"\n"), eq(true));
    expect_that!(item, contains_substring("upheap_id = \"i1\""));
    expect_that!(item, contains_substring("upheap_title = \"Measure the door\""));
    expect_that!(item, contains_substring("upheap_id = \"s1\""));
    expect_that!(item.ends_with("+++\nThe description.\n"), eq(true));
    // The second of two titles has its key added, and no description gives an empty text.
    let second = std::fs::read_to_string(root.join("Personal/Same title (ADA-2).md"))?;
    expect_that!(second.ends_with("+++\n"), eq(true));
    // A heap with children is a folder: its fields are the folder's, its text the index file's.
    let heap = std::fs::read_to_string(root.join("Personal/Personal.md"))?;
    expect_that!(heap, eq("What belongs here.\n\nIn two paragraphs.\n"));
    let heap_fields = std::fs::read_to_string(root.join("Personal/.node.toml"))?;
    expect_that!(heap_fields, contains_substring("type = \"upheap_heap\""));
    expect_that!(heap_fields, contains_substring("upheap_id = \"h1\""));
    expect_that!(root.join("Personal/Sub heap.md").exists(), eq(true));
    let second_version = std::fs::read_to_string(root.join("Personal/Documents/ADA-1/Document 1/2.md"))?;
    expect_that!(second_version.ends_with(&format!("+++\n{DOCUMENT_TWO}")), eq(true));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_fields_and_groups_it_declares_are_internal() -> Result<()> {
    let db = small_database().await?;
    let (_folder, grove) = new_graph()?;

    write_now(&grove, &db).await?;
    let declares = grove.get("")?["declares"].take();

    let of_task = &declares["types"]["upheap_task"]["fields"];
    expect_that!(of_task["need"]["internal"].as_bool(), some(eq(true)));
    expect_that!(of_task["steps"]["internal"].as_bool(), some(eq(true)));
    expect_that!(
        declares["fields"]["upheap_agents"]["internal"].as_bool(),
        some(eq(true))
    );
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_changed_title_moves_the_file_and_a_removed_row_deletes_it() -> Result<()> {
    let (db, folder, grove) = written_to_a_graph().await?;

    db.execute_unprepared("UPDATE items SET title = 'A new title' WHERE id = 'i2'")
        .await?;
    db.execute_unprepared("DELETE FROM heap_priorities").await?;
    let edits = plan(&read(&grove)?, &export(&db).await?)?;
    write_now(&grove, &db).await?;

    expect_that!(edits.len(), gt(0));
    expect_that!(folder.path().join("Personal/A new title.md").exists(), eq(true));
    expect_that!(folder.path().join("Personal/Same title (ADA-2).md").exists(), eq(false));
    expect_that!(write_now(&grove, &db).await?, eq(0));
    let rebuilt = store::open().await?;
    import(&grove, &rebuilt).await?;
    expect_that!(rows(&rebuilt).await?, eq(&rows(&db).await?));
    Ok(())
}

async fn count(db: &DatabaseConnection, table: &str) -> Result<i64> {
    use sea_orm::{DbBackend, Statement};
    let row = db
        .query_one_raw(Statement::from_string(
            DbBackend::Sqlite,
            format!("SELECT COUNT(*) AS n FROM \"{table}\""),
        ))
        .await?
        .context("a count")?;
    Ok(row.try_get("", "n")?)
}

#[gtest]
#[tokio::test]
async fn a_live_database_is_rebuilt_and_loses_what_pointed_at_what_the_graph_no_longer_has() -> Result<()> {
    // Arrange: the graph has the small database; the live one has also a team, a heap and an item the graph lacks,
    // with a membership and an audit entry that point at them, and a session of a person the graph has.
    let (folder, grove) = new_graph()?;
    write_now(&grove, &small_database().await?).await?;
    let live = small_database().await?;
    let statements = [
        "INSERT INTO teams (id, slug, name, created_at, version) VALUES ('t2', 'gone', 'Gone', 1000, 1)",
        "INSERT INTO heaps (id, team_id, slug, name, need_weight, age_weight, deadline_weight, value_weight, tags_weight, agents_prepare, created_at, version) VALUES ('h3', 't2', 'gone', 'Gone', 1, 1, 1, 1, 1, 0, 2000, 1)",
        "INSERT INTO items (id, heap_id, key, title, state, kind, stage, need, created_at, made_in_split, version) VALUES ('i3', 'h3', 'GONE-1', 'Gone', 'open', 'note', 'as_written', 'soon', 3000, 0, 1)",
        "INSERT INTO team_members (team_id, user_id, joined_at) VALUES ('t2', 'u1', 3500)",
        "INSERT INTO audit_log (id, team_id, heap_id, actor_user_id, action, entity_type, entity_id, diff, created_at) VALUES ('a1', 't2', 'h3', 'u1', 'item_created', 'item', 'i3', '{}', 3000)",
        "INSERT INTO sessions (token_hash, user_id, created_at, expires_at) VALUES ('s1', 'u1', 3000, 9000)",
    ];
    for statement in statements {
        live.execute_unprepared(statement)
            .await
            .with_context(|| statement.to_owned())?;
    }

    // Act
    import(&grove, &live).await?;

    // Assert
    expect_that!(rows(&live).await?, eq(&rows(&small_database().await?).await?));
    expect_that!(count(&live, "team_members").await?, eq(1));
    expect_that!(count(&live, "audit_log").await?, eq(0));
    expect_that!(count(&live, "sessions").await?, eq(1));
    drop(folder);
    Ok(())
}

#[gtest]
#[tokio::test]
async fn what_a_run_made_elsewhere_stays_when_its_item_is_deleted_in_the_graph() -> Result<()> {
    // Arrange: a run on the second item made the first, commented on it and suggested a change to the heap.
    let db = small_database().await?;
    for statement in [
        "INSERT INTO item_turns (id, item_id, reach, goal, source, opened_at) VALUES ('w9', 'i2', 'one', 'done', 'sent', 3500)",
        "INSERT INTO item_runs (id, item_id, turn_id, user_id, started_at, heard_at, from_stage) VALUES ('r9', 'i2', 'w9', 'u1', 3500, 3500, 'defined')",
        "UPDATE items SET created_run_id = 'r9' WHERE id = 'i1'",
        "INSERT INTO item_comments (id, item_id, number, body, created_by, created_at, run_id) VALUES ('c9', 'i1', 9, 'See the other', 'u1', 3600, 'r9')",
        "INSERT INTO heap_suggestions (id, heap_id, run_id, in_review, created_by, created_at, why, context) VALUES ('x9', 'h1', 'r9', 0, 'u1', 3600, 'It moved', 'New')",
    ] {
        db.execute_unprepared(statement)
            .await
            .with_context(|| statement.to_owned())?;
    }
    let (folder, grove) = new_graph()?;
    write_now(&grove, &db).await?;
    std::fs::remove_file(folder.path().join("Personal/Same title (ADA-2).md"))?;

    // Act
    let rebuilt = store::open().await?;
    import(&grove, &rebuilt).await?;

    // Assert: only the suggestions of the run that is still there.
    expect_that!(count(&rebuilt, "items").await?, eq(count(&db, "items").await? - 1));
    expect_that!(
        count(&rebuilt, "item_comments").await?,
        eq(count(&db, "item_comments").await?)
    );
    expect_that!(count(&rebuilt, "heap_suggestions").await?, eq(2));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_write_leaves_what_was_changed_in_the_graph_meanwhile() -> Result<()> {
    // Arrange: the graph holds the database; then someone edits an item's text and another item's title in the graph,
    // and the database changes a field of the first item, and another record.
    let (db, folder, grove) = written_to_a_graph().await?;
    let base = read(&grove)?;
    let first = folder.path().join("Personal/Same title.md");
    let text = std::fs::read_to_string(&first)?;
    std::fs::write(&first, text.replace("The description.", "Edited outside."))?;
    let second = folder.path().join("Personal/Same title (ADA-2).md");
    let text = std::fs::read_to_string(&second)?;
    std::fs::write(&second, format!("{text}Written outside.\n"))?;
    db.execute_unprepared("UPDATE items SET need = 'now' WHERE id = 'i1'")
        .await?;
    db.execute_unprepared("UPDATE heaps SET name = 'Home' WHERE id = 'h2'")
        .await?;

    // Act
    let applied = write(&grove, &db, &base).await?;

    // Assert: the database's changes are written, and the outside ones are still there.
    expect_that!(applied, gt(0));
    let first = std::fs::read_to_string(&first)?;
    expect_that!(first, contains_substring("Edited outside."));
    expect_that!(first, contains_substring("need = \"now\""));
    expect_that!(
        std::fs::read_to_string(&second)?,
        contains_substring("Written outside.")
    );
    expect_that!(folder.path().join("Personal/Home.md").exists(), eq(true));
    Ok(())
}

#[gtest]
#[tokio::test]
async fn the_team_has_no_folder_and_its_tags_come_back() -> Result<()> {
    let db = small_database().await?;
    let tag = "INSERT INTO tags (id, team_id, name, name_key, color, created_at, version) VALUES ('g2', 't1', 'Everywhere', 'everywhere', 'blue', 2000, 1)";
    db.execute_unprepared(tag).await?;
    let (folder, grove) = new_graph()?;

    write_now(&grove, &db).await?;
    let rebuilt = store::open().await?;
    import(&grove, &rebuilt).await?;

    let mut folders: Vec<_> = std::fs::read_dir(folder.path())?
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| !name.starts_with('.') && name != "graph.toml")
        .collect();
    folders.sort();
    expect_that!(folders, elements_are![eq("Personal")]);
    expect_that!(rows(&rebuilt).await?, eq(&rows(&db).await?));
    Ok(())
}

/// Lays the graph out as Grove 0.2.0 did: the root heap in a folder of the team, which has the team's fields, a tag and
/// its members.
fn lay_out_as_before(root: &std::path::Path) -> Result<()> {
    let team = root.join("ada");
    std::fs::create_dir(&team)?;
    std::fs::rename(root.join("Personal"), team.join("Personal"))?;
    std::fs::write(
        team.join(".node.toml"),
        "type = \"upheap_team\"\nupheap_id = \"t1\"\nslug = \"ada\"\nupheap_name = \"Ada\"\ncreated_at = 1000\nversion = 1\n\n\
         [[tags]]\nupheap_id = \"g2\"\nteam_id = \"t1\"\nupheap_name = \"Everywhere\"\nname_key = \"everywhere\"\n\
         color = \"blue\"\ncreated_at = 2000\nversion = 1\n\n\
         [[members]]\nteam_id = \"t1\"\nuser_id = \"u1\"\nrole = \"owner\"\njoined_at = 1000\n",
    )?;
    // A graph declares the types it was written with.
    let text = |field: &str| format!("{field} = {{ kind = \"text\" }}\n");
    let number = |field: &str| format!("{field} = {{ kind = \"number\" }}\n");
    let mut declared = std::fs::read_to_string(root.join(".tree.toml"))?;
    declared.push_str("\n[type.upheap_team]\n\n[type.upheap_team.fields]\n");
    declared.extend(["upheap_id", "slug", "upheap_name"].map(text));
    declared.extend(["created_at", "version"].map(number));
    let tag = ["upheap_id", "team_id", "upheap_name", "name_key", "color"].map(|field| text(field).trim().to_owned());
    let tag_numbers = ["created_at", "version"].map(|field| number(field).trim().to_owned());
    declared.push_str(&format!(
        "tags = {{ kind = \"group\", many = true, ordered = true, fields = {{ {}, {} }} }}\n",
        tag.join(", "),
        tag_numbers.join(", ")
    ));
    std::fs::write(root.join(".tree.toml"), declared)?;
    let own = root.join("graph.toml");
    let kept: String = std::fs::read_to_string(&own)?
        .lines()
        .filter(|line| !line.starts_with("upheap_teams"))
        .map(|line| format!("{line}\n"))
        .collect();
    std::fs::write(own, kept)?;
    Ok(())
}

#[gtest]
#[tokio::test]
async fn a_graph_with_a_folder_for_the_team_is_read_and_the_next_write_takes_the_folder_away() -> Result<()> {
    // Arrange
    let (folder, grove) = new_graph()?;
    write_now(&grove, &small_database().await?).await?;
    lay_out_as_before(folder.path())?;
    std::fs::write(folder.path().join("Mine.md"), "Not a task.\n")?;
    let rebuilt = store::open().await?;

    // Act
    let before = read(&grove)?;
    import(&grove, &rebuilt).await?;
    let read_as = rows(&rebuilt).await?;
    write(&grove, &rebuilt, &before).await?;

    // Assert
    let whole = small_database().await?;
    let tag = "INSERT INTO tags (id, team_id, name, name_key, color, created_at, version) VALUES ('g2', 't1', 'Everywhere', 'everywhere', 'blue', 2000, 1)";
    whole.execute_unprepared(tag).await?;
    expect_that!(read_as, eq(&rows(&whole).await?));
    expect_that!(count(&rebuilt, "team_members").await?, eq(1));
    expect_that!(is_old_layout(&before), eq(true));
    expect_that!(is_old_layout(&read(&grove)?), eq(false));
    expect_that!(folder.path().join("ada").exists(), eq(false));
    expect_that!(folder.path().join("Personal/Same title.md").is_file(), eq(true));
    expect_that!(
        std::fs::read_to_string(folder.path().join("Mine.md"))?,
        eq("Not a task.\n")
    );
    let again = store::open().await?;
    import(&grove, &again).await?;
    expect_that!(rows(&again).await?, eq(&read_as));
    Ok(())
}
