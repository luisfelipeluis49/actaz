import { formatAuthorityDate, legalAuthoritiesText as authText } from '../../../i18n/legalAuthorities';
import { legislationText as text } from '../../../i18n/legislation';
import { Detail, SectionCard } from '../../deadlines/surface';
import { OfficialSourceLink } from '../authorities/AuthorityBits';
import { safeHttpsUrl } from '../authorities/validity';
import type { NormDetail } from './types';

const t = text.show;

/** The visible text is the sanitized URL itself, so it always matches the link target. */
function SourceValue({ url }: { url: string }) {
    const safe = safeHttpsUrl(url);
    return (
        <OfficialSourceLink
            url={url}
            className="break-all"
            fallback={<span className="text-foreground-muted">{authText.noSafeSource}</span>}
        >
            {safe}
        </OfficialSourceLink>
    );
}

function Mono({ value, data }: { value: string; data: string }) {
    return (
        <code className="font-mono text-xs break-all text-foreground" {...{ [data]: '' }}>
            {value || '—'}
        </code>
    );
}

/** "Proveniência oficial": URN, official link, retrieval and verification dates, and integrity hash. */
export function NormProvenance({ norm }: { norm: NormDetail }) {
    return (
        <SectionCard id="norm-provenance" title={t.provenanceTitle} description={t.provenanceDescription}>
            <dl className="grid gap-4 sm:grid-cols-2" data-provenance>
                <div className="sm:col-span-2">
                    <Detail term={t.urnLabel}>
                        <Mono value={norm.urn} data="data-urn" />
                    </Detail>
                </div>
                <div className="sm:col-span-2">
                    <Detail term={t.sourceUrl}>
                        <SourceValue url={norm.source_url} />
                    </Detail>
                </div>
                <Detail term={t.retrievedLabel}>
                    <span className="tabular-nums" data-retrieved-at>
                        {norm.fetched_on_br}
                    </span>
                </Detail>
                <Detail term={t.checkedLabel}>
                    <span className="tabular-nums" data-checked-at>
                        {norm.validity_checked_at ? formatAuthorityDate(norm.validity_checked_at) : t.notChecked}
                    </span>
                </Detail>
                <div className="sm:col-span-2">
                    <Detail term={t.hashLabel}>
                        <Mono value={norm.content_sha256} data="data-sha256" />
                    </Detail>
                </div>
            </dl>
        </SectionCard>
    );
}
