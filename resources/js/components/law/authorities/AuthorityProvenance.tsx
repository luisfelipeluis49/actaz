import { SectionCard, Detail } from '../../deadlines/surface';
import { formatAuthorityDate, legalAuthoritiesText as text } from '../../../i18n/legalAuthorities';
import { OfficialSourceLink } from './AuthorityBits';
import { safeHttpsUrl } from './validity';
import type { AuthorityDetail } from './types';

const t = text.show;

function SourceValue({ url }: { url: string }) {
    const safe = safeHttpsUrl(url);
    return (
        <OfficialSourceLink
            url={url}
            className="break-all"
            fallback={<span className="text-foreground-muted">{text.noSafeSource}</span>}
        >
            {safe}
        </OfficialSourceLink>
    );
}

/** "Proveniência oficial": where and when the stored text came from, and its integrity hash. */
export function AuthorityProvenance({ authority }: { authority: AuthorityDetail }) {
    return (
        <SectionCard id="authority-provenance" title={t.provenanceTitle} description={t.provenanceDescription}>
            <dl className="grid gap-4 sm:grid-cols-2" data-provenance>
                <div className="sm:col-span-2">
                    <Detail term={t.sourceUrl}>
                        <SourceValue url={authority.source_url} />
                    </Detail>
                </div>
                <Detail term={t.editionLabel}>{authority.edition || '—'}</Detail>
                <Detail term={t.publishedLabel}>
                    <span className="tabular-nums" data-published-on>
                        {formatAuthorityDate(authority.published_on)}
                    </span>
                </Detail>
                <Detail term={t.retrievedLabel}>
                    <span className="tabular-nums" data-retrieved-at>
                        {formatAuthorityDate(authority.retrieved_at)}
                    </span>
                </Detail>
                <Detail term={t.checkedLabel}>
                    <span className="tabular-nums" data-checked-at>
                        {authority.validity_checked_at
                            ? formatAuthorityDate(authority.validity_checked_at)
                            : t.notChecked}
                    </span>
                </Detail>
                <div className="sm:col-span-2">
                    <Detail term={t.hashLabel}>
                        <code className="font-mono text-xs break-all text-foreground" data-sha256>
                            {authority.text_sha256}
                        </code>
                    </Detail>
                </div>
            </dl>
        </SectionCard>
    );
}
