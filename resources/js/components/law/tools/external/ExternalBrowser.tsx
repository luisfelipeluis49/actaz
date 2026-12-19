import { type FormEvent, useState } from 'react';

import { formatTimestampBR } from '../../../../i18n/cases';
import { connectorsPtBR as t } from '../../../../i18n/connectors';
import { formatVaultSizeBR } from '../../../../i18n/vault';
import { Badge, Button, Card, FormField, Input, Select } from '../../../ui';
import { type ExternalDrive, type ExternalItem, navigateBrowse } from './types';

type SearchProps = { drives: ExternalDrive[]; selectedDriveId: string | null; searchQuery: string | null };

function SearchForm({ drives, selectedDriveId, searchQuery }: SearchProps) {
    const [searchText, setSearchText] = useState(searchQuery ?? '');
    const driveId = selectedDriveId ?? undefined;
    const submit = (event: FormEvent) => {
        event.preventDefault();
        navigateBrowse({ drive_id: driveId, q: searchText.trim() || undefined });
    };
    const clear = () => {
        setSearchText('');
        navigateBrowse({ drive_id: driveId });
    };
    return (
        <form onSubmit={submit} className="flex flex-wrap items-end gap-3">
            <FormField id="drive-select" label={t.drivesLabel} className="min-w-[200px]">
                <Select
                    value={selectedDriveId ?? ''}
                    onChange={(e) =>
                        navigateBrowse({ drive_id: e.target.value || undefined, q: searchText.trim() || undefined })
                    }
                    placeholder={t.allDrives}
                    options={drives.map((drive) => ({ value: drive.id, label: drive.name }))}
                />
            </FormField>
            <FormField id="search-input" label={t.searchAction} className="min-w-[240px] flex-1">
                <Input
                    type="search"
                    value={searchText}
                    onChange={(e) => setSearchText(e.target.value)}
                    placeholder={t.searchPlaceholder}
                />
            </FormField>
            <Button type="submit">{t.searchAction}</Button>
            {searchQuery && (
                <Button variant="secondary" onClick={clear}>
                    {t.clearSearch}
                </Button>
            )}
        </form>
    );
}

type RowProps = { item: ExternalItem; canImport: boolean; onImport: (item: ExternalItem) => void };

function ItemAction({ item, canImport, onImport }: RowProps) {
    return (
        <div className="flex items-center gap-2">
            {item.is_folder ? (
                <Button
                    size="sm"
                    variant="secondary"
                    onClick={() => navigateBrowse({ drive_id: item.drive_id, folder_id: item.item_id })}
                >
                    {t.openFolder}
                </Button>
            ) : (
                canImport && (
                    <Button size="sm" variant="secondary" onClick={() => onImport(item)}>
                        {t.selectForImport}
                    </Button>
                )
            )}
        </div>
    );
}

function ItemRow({
    item,
    canImport,
    onImport,
}: {
    item: ExternalItem;
    canImport: boolean;
    onImport: (item: ExternalItem) => void;
}) {
    const size = item.size_bytes != null && !item.is_folder ? ` · ${formatVaultSizeBR(item.size_bytes)}` : '';
    return (
        <div className="flex flex-wrap items-center justify-between gap-4 py-3">
            <div className="min-w-0 flex-1">
                <div className="flex items-center gap-2">
                    <Badge>{item.is_folder ? t.folderBadge : t.fileBadge}</Badge>
                    <span className="truncate text-sm font-medium text-foreground">{item.name}</span>
                </div>
                <p className="mt-0.5 truncate text-xs text-foreground-muted">
                    {item.path}
                    {size}
                    {item.modified_at ? ` · ${formatTimestampBR(item.modified_at)}` : ''}
                </p>
            </div>
            <ItemAction item={item} canImport={canImport} onImport={onImport} />
        </div>
    );
}

type BrowserProps = SearchProps & {
    items: ExternalItem[];
    browseError: string | null;
    canImport: boolean;
    onImport: (item: ExternalItem) => void;
};

/** File browser: a solid surface, since it is a scrolling list people read through. */
export function ExternalBrowser(props: BrowserProps) {
    return (
        <Card as="section" className="p-5">
            <SearchForm drives={props.drives} selectedDriveId={props.selectedDriveId} searchQuery={props.searchQuery} />
            {props.browseError && (
                <p role="alert" className="mt-4 text-sm text-danger">
                    {props.browseError}
                </p>
            )}
            <div className="mt-5 divide-y divide-border">
                {props.items.length === 0 ? (
                    <p className="py-6 text-sm text-foreground-muted">{t.emptyItems}</p>
                ) : (
                    props.items.map((item) => (
                        <ItemRow
                            key={`${item.drive_id}:${item.item_id}`}
                            item={item}
                            canImport={props.canImport}
                            onImport={props.onImport}
                        />
                    ))
                )}
            </div>
        </Card>
    );
}
