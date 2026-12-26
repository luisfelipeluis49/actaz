use super::*;

async fn fetch_browse_data(
    connector: &MicrosoftGraphConnector,
    token: &str,
    drive_id: Option<&str>,
    folder_id: Option<&str>,
    search_q: Option<&str>,
) -> Result<(Vec<ExternalDrive>, Vec<ExternalItem>), ConnectorError> {
    let drives = connector.list_drives(token).await?;
    let items = connector.list_items(token, drive_id, folder_id, search_q).await?;
    Ok((drives, items))
}

/// Why browsing failed: the connection needs a new sign-in, or another error to show.
enum BrowseFailure {
    Reconnect,
    Other(String),
}

impl From<ConnectorError> for BrowseFailure {
    fn from(err: ConnectorError) -> Self {
        match err {
            ConnectorError::ReconnectRequired => Self::Reconnect,
            other => Self::Other(other.to_string()),
        }
    }
}

/// What the browse screen lists, and where a user's folder selection points.
struct BrowseTarget<'a> {
    transport: Arc<dyn ConnectorTransport>,
    config: &'a Section<MicrosoftConnector>,
    firm_id: i64,
    user_id: i64,
    drive_id: Option<&'a str>,
    folder_id: Option<&'a str>,
    search_q: Option<&'a str>,
}

impl BrowseTarget<'_> {
    async fn fetch(
        &self,
        connector: &MicrosoftGraphConnector,
        token: &str,
    ) -> Result<(Vec<ExternalDrive>, Vec<ExternalItem>), ConnectorError> {
        fetch_browse_data(connector, token, self.drive_id, self.folder_id, self.search_q).await
    }

    async fn browse(&self) -> Result<(Vec<ExternalDrive>, Vec<ExternalItem>), BrowseFailure> {
        let transport = self.transport.as_ref();
        let token = oauth::get_valid_access_token(transport, self.config, self.firm_id, self.user_id).await?;
        let connector = MicrosoftGraphConnector::new(Arc::clone(&self.transport));
        match self.fetch(&connector, &token).await {
            Ok(data) => Ok(data),
            Err(ConnectorError::Unauthorized | ConnectorError::ReconnectRequired) => {
                self.browse_after_refresh(&connector).await
            }
            Err(err) => Err(err.into()),
        }
    }

    async fn browse_after_refresh(
        &self,
        connector: &MicrosoftGraphConnector,
    ) -> Result<(Vec<ExternalDrive>, Vec<ExternalItem>), BrowseFailure> {
        let transport = self.transport.as_ref();
        let token = oauth::force_refresh_access_token(transport, self.config, self.firm_id, self.user_id).await?;
        match self.fetch(connector, &token).await {
            Ok(data) => Ok(data),
            Err(ConnectorError::Unauthorized | ConnectorError::ReconnectRequired) => {
                let _ = oauth::mark_reconnect_required(self.firm_id, self.user_id).await;
                Err(BrowseFailure::Reconnect)
            }
            Err(err) => Err(err.into()),
        }
    }
}

/// The connection state and listing shown on the browse screen.
pub(super) struct BrowseState<'a> {
    pub(super) connection_status: &'static str,
    pub(super) account_label: Option<String>,
    pub(super) drives: Vec<ExternalDrive>,
    pub(super) items: Vec<ExternalItem>,
    pub(super) browse_error: Option<String>,
    pub(super) drive_id: Option<&'a str>,
    pub(super) folder_id: Option<&'a str>,
    pub(super) search_q: Option<&'a str>,
}

pub(super) async fn browse_state<'a>(
    user: &User,
    firm_id: i64,
    configured: bool,
    config: &'a Section<MicrosoftConnector>,
    transport: Arc<dyn ConnectorTransport>,
    query: &'a BrowseQuery,
) -> laravel::Result<BrowseState<'a>> {
    let connection = find_connection(configured, firm_id, user.id).await?;
    let (mut connection_status, account_label) = connection_summary(connection.as_ref());
    let target = BrowseTarget {
        transport,
        config,
        firm_id,
        user_id: user.id,
        drive_id: query.drive_id.as_deref().map(str::trim).filter(|s| !s.is_empty()),
        folder_id: query.folder_id.as_deref().map(str::trim).filter(|s| !s.is_empty()),
        search_q: query.q.as_deref().map(str::trim).filter(|s| !s.is_empty()),
    };
    let (mut drives, mut items, mut browse_error) = (Vec::new(), Vec::new(), None);
    if configured && connection_status == "connected" {
        match target.browse().await {
            Ok((d, list)) => (drives, items) = (d, list),
            Err(BrowseFailure::Reconnect) => connection_status = STATUS_RECONNECT_REQUIRED,
            Err(BrowseFailure::Other(message)) => browse_error = Some(message),
        }
    }
    Ok(BrowseState {
        connection_status,
        account_label,
        drives,
        items,
        browse_error,
        drive_id: target.drive_id,
        folder_id: target.folder_id,
        search_q: target.search_q,
    })
}

async fn find_connection(configured: bool, firm_id: i64, user_id: i64) -> laravel::Result<Option<ConnectorConnection>> {
    if !configured {
        return Ok(None);
    }
    ConnectorConnection::query()
        .filter(
            ConnectorConnection::firm_id.eq(firm_id)
                & ConnectorConnection::user_id.eq(user_id)
                & ConnectorConnection::provider.eq(PROVIDER_MICROSOFT_365),
        )
        .first()
        .await
}

fn connection_summary(connection: Option<&ConnectorConnection>) -> (&'static str, Option<String>) {
    let status = match connection {
        None => "disconnected",
        // Tokens that no key opens cannot be used, so the person has to connect again.
        Some(c) if c.status == STATUS_CONNECTED && c.has_readable_tokens() => "connected",
        Some(_) => STATUS_RECONNECT_REQUIRED,
    };
    let account_label = connection.and_then(|c| c.account_label_encrypted.shown("connector_connections", c.id));
    (status, account_label)
}
