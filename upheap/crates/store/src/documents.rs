//! An item's documents, their versions and the blocks of each version. Every row is written once and never changed,
//! so publishing never touches an existing row (architecture.md, Data model). Rows are never deleted.

use domain::comment::CommentBody;
use domain::document::{
    Block, BlockKey, BlockKind, Document, DocumentComment, DocumentCommentNumber, DocumentNumber, DocumentVersion,
    VersionNumber,
};
use domain::document_image::{ImageAddress, ImageType};
use domain::item::Title;
use domain::{DocumentId, DocumentVersionId, ItemId, Timestamp};

use sea_orm::sea_query::{Expr, OnConflict};
use sea_orm::{
    ActiveValue::Set, ColumnTrait, ConnectionTrait, EntityTrait, FromQueryResult, QueryFilter, QueryOrder, QuerySelect,
    Select,
};

use crate::StoreError;
use crate::codes::{RowReader, id_to_db, number_to_db};
use crate::entities::{document_blocks, document_comments, document_images, document_versions, item_documents};
use crate::queries::{join, read_all, read_one};

const DOCUMENTS: &str = "item_documents";
const VERSIONS: &str = "document_versions";
const BLOCKS: &str = "document_blocks";
const COMMENTS: &str = "document_comments";
const IMAGES: &str = "document_images";

/// Rows per statement when inserting blocks: well under the bind-parameter limit of SQLite at 6 columns a row.
const BLOCK_CHUNK: usize = 500;

/// Inserts a new document.
pub async fn insert_document(db: &impl ConnectionTrait, document: &Document) -> Result<(), StoreError> {
    let id = id_to_db(document.id);
    let number = number_to_db(document.number.get(), "number", DOCUMENTS, &id)?;
    item_documents::Entity::insert(item_documents::ActiveModel {
        id: Set(id),
        item_id: Set(id_to_db(document.item_id)),
        number: Set(number),
    })
    .exec_without_returning(db)
    .await?;
    Ok(())
}

/// Inserts a new version of a document with its `source` and the `blocks` the source was split into.
pub async fn insert_version(
    db: &impl ConnectionTrait,
    version: &DocumentVersion,
    source: &str,
    blocks: &[Block],
) -> Result<(), StoreError> {
    let id = id_to_db(version.id);
    let number = number_to_db(version.number.get(), "number", VERSIONS, &id)?;
    document_versions::Entity::insert(document_versions::ActiveModel {
        id: Set(id.clone()),
        document_id: Set(id_to_db(version.document_id)),
        number: Set(number),
        title: Set(version.title.as_str().to_owned()),
        source: Set(source.to_owned()),
        created_by: Set(id_to_db(version.created_by)),
        created_at: Set(version.created_at.as_millis()),
        run_id: Set(version.run_id.map(id_to_db)),
    })
    .exec_without_returning(db)
    .await?;
    let rows = blocks
        .iter()
        .map(|block| block_to_row(&id, block))
        .collect::<Result<Vec<_>, _>>()?;
    for chunk in rows.chunks(BLOCK_CHUNK) {
        document_blocks::Entity::insert_many(chunk.to_vec())
            .exec_without_returning(db)
            .await?;
    }
    Ok(())
}

/// The document of `item_id` with `number`, if it has one.
pub async fn find_document(
    db: &impl ConnectionTrait,
    item_id: ItemId,
    number: DocumentNumber,
) -> Result<Option<Document>, StoreError> {
    // A number that doesn't fit the column can't be stored, so there is no such document.
    let Ok(number) = i32::try_from(number.get()) else {
        return Ok(None);
    };
    let query = item_documents::Entity::find()
        .filter(item_documents::Column::ItemId.eq(id_to_db(item_id)))
        .filter(item_documents::Column::Number.eq(number));
    read_one(db, query, to_document).await
}

/// The documents of `item_id` in number order.
pub async fn list_documents(db: &impl ConnectionTrait, item_id: ItemId) -> Result<Vec<Document>, StoreError> {
    let query = item_documents::Entity::find()
        .filter(item_documents::Column::ItemId.eq(id_to_db(item_id)))
        .order_by_asc(item_documents::Column::Number);
    read_all(db, query, to_document).await
}

/// The numbers of the versions of `document_id`, in no particular order, as [`list_documents`] reads. Only the numbers:
/// a version's source can be large.
pub async fn list_version_numbers(
    db: &impl ConnectionTrait,
    document_id: DocumentId,
) -> Result<Vec<VersionNumber>, StoreError> {
    let query = document_versions::Entity::find()
        .select_only()
        .column(document_versions::Column::Number)
        .filter(document_versions::Column::DocumentId.eq(id_to_db(document_id)));
    let numbers = query.into_tuple::<i32>().all(db).await?;
    numbers
        .into_iter()
        .map(|raw| RowReader::new(VERSIONS, "numbers").positive("number", raw, VersionNumber::new))
        .collect()
}

/// A version row without its source.
#[derive(FromQueryResult)]
struct VersionHeader {
    id: String,
    document_id: String,
    number: i32,
    title: String,
    created_by: String,
    created_at: i64,
    run_id: Option<String>,
}

/// `select` joined with the document that its rows are of, by their `document_id`.
fn in_documents<E: EntityTrait>(select: Select<E>, document_id: E::Column) -> Select<E> {
    join(select, item_documents::Entity, document_id, item_documents::Column::Id)
}

/// The versions of every document of `item_id` without their sources, by document and then number.
pub async fn list_versions_in_item(
    db: &impl ConnectionTrait,
    item_id: ItemId,
) -> Result<Vec<DocumentVersion>, StoreError> {
    let query = in_documents(version_headers(), document_versions::Column::DocumentId)
        .filter(item_documents::Column::ItemId.eq(id_to_db(item_id)))
        .order_by_asc(item_documents::Column::Number);
    read_headers(db, query).await
}

/// The versions of `document_id` without their sources, in number order.
pub async fn list_versions(
    db: &impl ConnectionTrait,
    document_id: DocumentId,
) -> Result<Vec<DocumentVersion>, StoreError> {
    let query = version_headers().filter(document_versions::Column::DocumentId.eq(id_to_db(document_id)));
    read_headers(db, query).await
}

fn version_headers() -> Select<document_versions::Entity> {
    document_versions::Entity::find().select_only().columns([
        document_versions::Column::Id,
        document_versions::Column::DocumentId,
        document_versions::Column::Number,
        document_versions::Column::Title,
        document_versions::Column::CreatedBy,
        document_versions::Column::CreatedAt,
        document_versions::Column::RunId,
    ])
}

async fn read_headers(
    db: &impl ConnectionTrait,
    query: Select<document_versions::Entity>,
) -> Result<Vec<DocumentVersion>, StoreError> {
    let rows = query
        .order_by_asc(document_versions::Column::Number)
        .into_model::<VersionHeader>()
        .all(db)
        .await?;
    rows.into_iter().map(to_version).collect()
}

/// The source of a version, exactly as it was published. `None` if there is no such version.
pub async fn find_source(
    db: &impl ConnectionTrait,
    version_id: DocumentVersionId,
) -> Result<Option<String>, StoreError> {
    let source = document_versions::Entity::find_by_id(id_to_db(version_id))
        .select_only()
        .column(document_versions::Column::Source)
        .into_tuple::<String>()
        .one(db)
        .await?;
    Ok(source)
}

/// The blocks of a version in source order.
pub async fn list_blocks(db: &impl ConnectionTrait, version_id: DocumentVersionId) -> Result<Vec<Block>, StoreError> {
    let query = document_blocks::Entity::find()
        .filter(document_blocks::Column::VersionId.eq(id_to_db(version_id)))
        .order_by_asc(document_blocks::Column::Place);
    read_all(db, query, to_block).await
}

fn block_to_row(version_id: &str, block: &Block) -> Result<document_blocks::ActiveModel, StoreError> {
    let offset =
        |value: usize| i32::try_from(value).map_err(|_| StoreError::corrupt(BLOCKS, version_id, "offset overflow"));
    Ok(document_blocks::ActiveModel {
        version_id: Set(version_id.to_owned()),
        place: Set(number_to_db(block.place, "number", BLOCKS, version_id)?),
        kind: Set(block.kind.code().to_owned()),
        start_offset: Set(offset(block.start)?),
        end_offset: Set(offset(block.end)?),
        key: Set(block.key.as_str().to_owned()),
    })
}

fn to_document(row: item_documents::Model) -> Result<Document, StoreError> {
    let read = RowReader::new(DOCUMENTS, &row.id);
    let number = read.positive("number", row.number, DocumentNumber::new)?;
    Ok(Document {
        id: read.id(&row.id)?,
        item_id: read.id(&row.item_id)?,
        number,
    })
}

fn to_version(row: VersionHeader) -> Result<DocumentVersion, StoreError> {
    let read = RowReader::new(VERSIONS, &row.id);
    let number = read.positive("number", row.number, VersionNumber::new)?;
    Ok(DocumentVersion {
        id: read.id(&row.id)?,
        document_id: read.id(&row.document_id)?,
        number,
        title: Title::parse(&row.title).map_err(|error| read.corrupt(format!("title: {error}")))?,
        created_by: read.id(&row.created_by)?,
        created_at: read.timestamp(row.created_at)?,
        run_id: read.optional_id(row.run_id.as_deref())?,
    })
}

/// The kind stored as `code`. Chart blocks are no longer told apart: documents written while they were are read as the
/// code blocks they hold.
fn block_kind(code: &str) -> Option<BlockKind> {
    match code {
        "chart" => Some(BlockKind::Code),
        _ => BlockKind::from_code(code),
    }
}

fn to_block(row: document_blocks::Model) -> Result<Block, StoreError> {
    let read = RowReader::new(BLOCKS, &row.version_id);
    let offset = |value: i32| usize::try_from(value).map_err(|_| read.corrupt(format!("offset {value} is negative")));
    Ok(Block {
        place: read.not_negative("place", row.place)?,
        kind: read.code("kind", &row.kind, block_kind)?,
        start: offset(row.start_offset)?,
        end: offset(row.end_offset)?,
        key: BlockKey::new(row.key),
    })
}

/// Inserts a new comment on a document.
pub async fn insert_document_comment(db: &impl ConnectionTrait, comment: &DocumentComment) -> Result<(), StoreError> {
    let id = id_to_db(comment.id);
    let reply_to = comment
        .reply_to
        .map(|number| number_to_db(number.get(), "number", COMMENTS, &id))
        .transpose()?;
    document_comments::Entity::insert(document_comments::ActiveModel {
        number: Set(number_to_db(comment.number.get(), "number", COMMENTS, &id)?),
        id: Set(id),
        document_id: Set(id_to_db(comment.document_id)),
        version_id: Set(id_to_db(comment.version_id)),
        block_key: Set(comment.block.as_ref().map(|block| block.as_str().to_owned())),
        reply_to: Set(reply_to),
        body: Set(comment.body.as_str().to_owned()),
        created_by: Set(id_to_db(comment.created_by)),
        created_at: Set(comment.created_at.as_millis()),
        run_id: Set(comment.run_id.map(id_to_db)),
    })
    .exec_without_returning(db)
    .await?;
    Ok(())
}

/// The comments of `document_id` in number order.
pub async fn list_document_comments(
    db: &impl ConnectionTrait,
    document_id: DocumentId,
) -> Result<Vec<DocumentComment>, StoreError> {
    let query = document_comments::Entity::find()
        .filter(document_comments::Column::DocumentId.eq(id_to_db(document_id)))
        .order_by_asc(document_comments::Column::Number);
    read_all(db, query, to_document_comment).await
}

/// The document and the time of every comment on the documents of `item_id`, which is all that counting them needs.
pub async fn list_document_comment_times_in_item(
    db: &impl ConnectionTrait,
    item_id: ItemId,
) -> Result<Vec<(DocumentId, Timestamp)>, StoreError> {
    let times = document_comments::Entity::find()
        .select_only()
        .column(document_comments::Column::DocumentId)
        .column(document_comments::Column::CreatedAt);
    let rows = in_documents(times, document_comments::Column::DocumentId)
        .filter(item_documents::Column::ItemId.eq(id_to_db(item_id)))
        .into_tuple::<(String, i64)>()
        .all(db)
        .await?;
    rows.into_iter()
        .map(|(document_id, created_at)| {
            let read = RowReader::new(COMMENTS, &document_id);
            Ok((read.id(&document_id)?, read.timestamp(created_at)?))
        })
        .collect()
}

fn to_document_comment(row: document_comments::Model) -> Result<DocumentComment, StoreError> {
    let read = RowReader::new(COMMENTS, &row.id);
    let number = |raw: i32| read.positive("number", raw, DocumentCommentNumber::new);
    Ok(DocumentComment {
        id: read.id(&row.id)?,
        document_id: read.id(&row.document_id)?,
        number: number(row.number)?,
        version_id: read.id(&row.version_id)?,
        block: row.block_key.map(BlockKey::new),
        reply_to: row.reply_to.map(number).transpose()?,
        body: CommentBody::from_stored(row.body),
        created_by: read.id(&row.created_by)?,
        created_at: read.timestamp(row.created_at)?,
        run_id: read.optional_id(row.run_id.as_deref())?,
    })
}

/// Stores an image of an item under its address. When the item has it already (the same bytes are the same address),
/// the row that is there is left as it is.
pub async fn insert_image(
    db: &impl ConnectionTrait,
    id: uuid::Uuid,
    item_id: ItemId,
    address: &ImageAddress,
    image_type: ImageType,
    bytes: Vec<u8>,
    created_at: Timestamp,
) -> Result<(), StoreError> {
    document_images::Entity::insert(document_images::ActiveModel {
        id: Set(id_to_db(id)),
        item_id: Set(id_to_db(item_id)),
        sha256: Set(address.sha().to_owned()),
        content_type: Set(image_type.content_type().to_owned()),
        bytes: Set(bytes),
        created_at: Set(created_at.as_millis()),
    })
    .on_conflict(
        OnConflict::columns([document_images::Column::ItemId, document_images::Column::Sha256])
            .do_nothing()
            .to_owned(),
    )
    .exec_without_returning(db)
    .await?;
    Ok(())
}

/// How many images the item stores and their bytes together, every one counted whether a version names it or not.
/// Reads each image's length, not its bytes; the count of images per item is capped, so the rows are few.
pub async fn measure_item_images(db: &impl ConnectionTrait, item_id: ItemId) -> Result<(u64, u64), StoreError> {
    let lengths = document_images::Entity::find()
        .select_only()
        .expr(image_length())
        .filter(document_images::Column::ItemId.eq(id_to_db(item_id)))
        .into_tuple::<i64>()
        .all(db)
        .await?;
    let bytes = lengths.iter().map(|length| u64::try_from(*length).unwrap_or(0)).sum();
    Ok((lengths.len() as u64, bytes))
}

/// The byte length of an image's `bytes` column.
fn image_length() -> sea_orm::sea_query::SimpleExpr {
    Expr::cust("LENGTH(bytes)")
}

/// Whether the item has the image with hash `sha`. Reads no bytes.
pub async fn has_image(db: &impl ConnectionTrait, item_id: ItemId, sha: &str) -> Result<bool, StoreError> {
    let found = document_images::Entity::find()
        .select_only()
        .column(document_images::Column::Id)
        .filter(document_images::Column::ItemId.eq(id_to_db(item_id)))
        .filter(document_images::Column::Sha256.eq(sha))
        .into_tuple::<String>()
        .one(db)
        .await?;
    Ok(found.is_some())
}

/// The type and bytes of the image of `item_id` with hash `sha`, if it has one.
pub async fn find_image(
    db: &impl ConnectionTrait,
    item_id: ItemId,
    sha: &str,
) -> Result<Option<(ImageType, Vec<u8>)>, StoreError> {
    let row = document_images::Entity::find()
        .filter(document_images::Column::ItemId.eq(id_to_db(item_id)))
        .filter(document_images::Column::Sha256.eq(sha))
        .one(db)
        .await?;
    row.map(|row| {
        let image_type =
            RowReader::new(IMAGES, &row.id).code("content type", &row.content_type, ImageType::from_code)?;
        Ok((image_type, row.bytes))
    })
    .transpose()
}
