use sea_orm::entity::prelude::*;

#[sea_orm::model]
#[derive(Clone, Debug, PartialEq, Eq, DeriveEntityModel)]
#[sea_orm(table_name = "heap_suggestions")]
pub struct Model {
    #[sea_orm(primary_key, auto_increment = false)]
    pub id: String,
    pub heap_id: String,
    pub run_id: String,
    pub in_review: bool,
    pub created_by: String,
    pub created_at: i64,
    pub why: String,
    pub context: Option<String>,
    pub base_context: Option<String>,
    pub links: Option<String>,
    pub ended_at: Option<i64>,
    pub outcome: Option<String>,
    pub because: Option<String>,
}

impl ActiveModelBehavior for ActiveModel {}
