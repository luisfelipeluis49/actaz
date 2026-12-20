import { router, useForm } from '@inertiajs/react';
import { useState } from 'react';

import { labelFor } from '../../../i18n/publications';
import { watchlistBasePath, watchlistKindLabels, watchlistText } from '../../../i18n/publicationWatchlists';
import { Badge, Button, Dialog, Table, TableBody, TableCell, TableEmpty, TableHead, TableHeaderCell } from '../../ui';
import { ErrorText } from './ErrorText';
import { firstError, httpErrorMessage, type WatchlistRow } from './types';

const text = watchlistText.watchlists;
const removeText = watchlistText.remove;

function useDelete(watchlist: WatchlistRow, onClose: () => void) {
    const form = useForm({});
    const [serverError, setServerError] = useState('');
    const error = serverError || firstError(form.errors);
    function confirm() {
        setServerError('');
        form.clearErrors();
        form.delete(`${watchlistBasePath}/${watchlist.id}`, {
            preserveScroll: true,
            onSuccess: onClose,
            onHttpException: (response) => {
                setServerError(httpErrorMessage(response, removeText.failed));
                return false;
            },
        });
    }
    return { confirm, error, processing: form.processing };
}

function DeleteWatchlistDialog({ watchlist, onClose }: { watchlist: WatchlistRow; onClose: () => void }) {
    const { confirm, error, processing } = useDelete(watchlist, onClose);
    return (
        <Dialog
            open
            onClose={onClose}
            size="sm"
            title={removeText.title}
            description={removeText.description(watchlist.term)}
            closeLabel={removeText.close}
            footer={
                <>
                    <Button variant="ghost" onClick={onClose}>
                        {removeText.cancel}
                    </Button>
                    <Button variant="danger" onClick={confirm} loading={processing} data-watchlist-delete-confirm>
                        {removeText.confirm}
                    </Button>
                </>
            }
        >
            <p className="text-sm text-foreground-muted">{removeText.linkedHint}</p>
            <ErrorText message={error} className="mt-3" data-watchlist-delete-error />
        </Dialog>
    );
}

function RowActions({
    watchlist,
    onError,
    onDelete,
}: {
    watchlist: WatchlistRow;
    onError: (m: string) => void;
    onDelete: () => void;
}) {
    const [busy, setBusy] = useState(false);
    function toggle() {
        setBusy(true);
        router.post(
            `${watchlistBasePath}/${watchlist.id}/alternar`,
            {},
            {
                preserveScroll: true,
                onHttpException: (response) => {
                    onError(httpErrorMessage(response, text.toggleFailed));
                    return false;
                },
                onFinish: () => setBusy(false),
            },
        );
    }
    return (
        <div className="flex flex-wrap gap-2">
            <Button size="sm" variant="secondary" onClick={toggle} loading={busy} data-watchlist-toggle={watchlist.id}>
                {watchlist.active ? text.pause : text.resume}
                <span className="sr-only"> — {watchlist.term}</span>
            </Button>
            <Button size="sm" variant="ghost" onClick={onDelete} data-watchlist-delete={watchlist.id}>
                {text.remove}
                <span className="sr-only"> — {watchlist.term}</span>
            </Button>
        </div>
    );
}

function TermCell({ row }: { row: WatchlistRow }) {
    return (
        <TableCell>
            <span className="font-medium">{row.contact_name ?? row.term}</span>
            {row.contact_name && row.contact_name !== row.term && (
                <span className="block text-xs text-foreground-muted">{row.term}</span>
            )}
        </TableCell>
    );
}

function StatusBadge({ active }: { active: boolean }) {
    return (
        <Badge tone={active ? 'success' : 'neutral'} data-watchlist-status={active ? 'active' : 'paused'}>
            {active ? text.active : text.paused}
        </Badge>
    );
}

function WatchlistRowView({
    row,
    canManage,
    onError,
    onDelete,
}: {
    row: WatchlistRow;
    canManage: boolean;
    onError: (m: string) => void;
    onDelete: () => void;
}) {
    return (
        <tr className="bg-surface hover:bg-surface-subtle" data-watchlist-row={row.id}>
            <TableCell>
                <Badge tone={row.kind === 'contact' ? 'info' : 'gold'}>{labelFor(watchlistKindLabels, row.kind)}</Badge>
            </TableCell>
            <TermCell row={row} />
            <TableCell className="max-w-xs break-words text-foreground-muted">
                {row.purpose_note ?? text.noPurpose}
            </TableCell>
            <TableCell>
                <StatusBadge active={row.active} />
            </TableCell>
            <TableCell className="tabular-nums">{row.pending_hits_count}</TableCell>
            {canManage && (
                <TableCell>
                    <RowActions watchlist={row} onError={onError} onDelete={onDelete} />
                </TableCell>
            )}
        </tr>
    );
}

/** Registered names and terms. Managers can pause, resume and delete; everyone else reads. */
export function WatchlistTable({ watchlists, canManage }: { watchlists: WatchlistRow[]; canManage: boolean }) {
    const [deleting, setDeleting] = useState<WatchlistRow | null>(null);
    const [error, setError] = useState('');
    const columns = canManage ? text.columns : text.columns.slice(0, -1);
    return (
        <>
            <ErrorText message={error} className="mb-3" />
            <Table caption={text.caption} captionHidden>
                <TableHead>
                    <tr>
                        {columns.map((column) => (
                            <TableHeaderCell key={column}>{column}</TableHeaderCell>
                        ))}
                    </tr>
                </TableHead>
                <TableBody>
                    {watchlists.length === 0 && <TableEmpty colSpan={columns.length}>{text.empty}</TableEmpty>}
                    {watchlists.map((row) => (
                        <WatchlistRowView
                            key={row.id}
                            row={row}
                            canManage={canManage}
                            onError={setError}
                            onDelete={() => setDeleting(row)}
                        />
                    ))}
                </TableBody>
            </Table>
            {deleting && <DeleteWatchlistDialog watchlist={deleting} onClose={() => setDeleting(null)} />}
        </>
    );
}
