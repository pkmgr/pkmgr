use pkmgr::core::traits::{BinaryManager, LanguageManager};
use pkmgr::core::transaction::TransactionManager;
use std::path::PathBuf;

#[test]
fn public_library_manager_traits_and_transaction_accessor_remain_available() {
    let _: Option<&dyn LanguageManager> = None;
    let _: Option<&dyn BinaryManager> = None;

    let mut transactions = TransactionManager::new(PathBuf::new());
    assert!(transactions.current_transaction_mut().is_none());
}
