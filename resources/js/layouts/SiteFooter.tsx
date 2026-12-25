import { Link } from '@inertiajs/react';
import type { ReactNode } from 'react';

import PublicSiteIdentity, { type PublicIdentity } from '../components/site/PublicSiteIdentity';
import { areaHref, PORTAL_PATH, type PublicSite, usePublicSite } from '../components/site/publicSite';
import { SiteBrand } from '../components/site/SiteBrand';
import { Container, cx, Line, type } from '../components/site/ui';
import cloverLogo from '../../images/site/clover-logo.png';
import footerDivider from '../../images/site/footer-divider-1004.svg';
import footerDividerWide from '../../images/site/footer-divider-1596.svg';
import iconCall from '../../images/site/icon-call-light.svg';
import iconFacebook from '../../images/site/icon-facebook.svg';
import iconInstagram from '../../images/site/icon-instagram.svg';
import iconLinkedin from '../../images/site/icon-linkedin.svg';
import iconLocation from '../../images/site/icon-location-light.svg';
import iconMessage from '../../images/site/icon-message-light.svg';

const linkCls = 'hover:text-gold';
const listCls = 'flex flex-col gap-[0.9375rem]';

function Column({ title, wide, children }: { title: ReactNode; wide?: boolean; children: ReactNode }) {
    return (
        <div className={cx('flex min-w-0 flex-col gap-5', wide && 'col-span-2 md:col-span-1')}>
            {title}
            {children}
        </div>
    );
}

function Links({ items }: { items: [label: string, href: string][] }) {
    return (
        <>
            {items.map(([label, href]) => (
                <li key={href}>
                    <Link href={href} className={linkCls}>
                        {label}
                    </Link>
                </li>
            ))}
        </>
    );
}

/** The slogan and the social icons are part of the design of the demo firm. */
function DemoColumn({ tagline }: { tagline: string }) {
    const title = (
        <Link href="/escritorio" className={cx(type.h6, linkCls)}>
            Escritório
        </Link>
    );
    return (
        <Column title={title} wide>
            <p className="max-w-[16rem] xl:max-w-[max(12.5dvw,12rem)]">{tagline}</p>
            <div className="flex gap-[0.9375rem]">
                <img src={iconFacebook} alt="Facebook" className="size-6" />
                <img src={iconLinkedin} alt="LinkedIn" className="size-6" />
                <img src={iconInstagram} alt="Instagram" className="size-6" />
            </div>
        </Column>
    );
}

function AreasColumn({ areas }: { areas: PublicSite['practice_areas'] }) {
    const title = (
        <Link href="/atuacao" className={cx(type.h6, linkCls)}>
            Atuação
        </Link>
    );
    return (
        <Column title={title}>
            <ul className={listCls}>
                <Links items={areas.slice(0, 4).map((area) => [area.title, areaHref(area.slug)])} />
                {areas.length > 4 && <Links items={[['Ver Mais', '/atuacao']]} />}
            </ul>
        </Column>
    );
}

function ContactItem({ icon, pad, children }: { icon: string; pad: string; children: ReactNode }) {
    return (
        <li className="flex items-center gap-[0.9375rem]">
            <img src={icon} alt="" className={cx('size-6 shrink-0', pad)} />
            {children}
        </li>
    );
}

function ContactColumn({ site }: { site: PublicSite }) {
    if (!site.phone && !site.address && !site.email) return null;
    return (
        <Column title={<p className={type.h6}>Contato</p>} wide>
            <ul className={listCls}>
                {site.phone && (
                    <ContactItem icon={iconCall} pad="p-[0.1rem]">
                        <a href={`tel:${site.phone.number}`} className={linkCls}>
                            {site.phone.text}
                        </a>
                    </ContactItem>
                )}
                {site.address && (
                    <ContactItem icon={iconLocation} pad="px-[0.225rem] py-[0.125rem]">
                        <span className="max-w-[20rem]">{site.address}</span>
                    </ContactItem>
                )}
                {site.email && (
                    <ContactItem icon={iconMessage} pad="px-[0.0625rem] py-[0.125rem]">
                        <a href={`mailto:${site.email}`} className={cx('break-all', linkCls)}>
                            {site.email}
                        </a>
                    </ContactItem>
                )}
            </ul>
        </Column>
    );
}

function navigation(site: PublicSite, canBook: boolean): [string, string][] {
    const office: [string, string][] = site.has_office ? [['Escritório', '/escritorio']] : [];
    const booking: [string, string][] = canBook ? [['Agendamento', '/agendamento']] : [];
    return [['Home', '/'], ...office, ['Clientes', '/clientes'], ...booking, ['Contato', '/contato']];
}

function FooterColumns({ site, canBook }: { site: PublicSite; canBook: boolean }) {
    return (
        <div className="grid w-full grid-cols-2 gap-10 text-lg md:grid-cols-3 xl:flex xl:justify-between">
            {site.demo && <DemoColumn tagline={site.demo.tagline} />}
            {site.practice_areas.length > 0 && <AreasColumn areas={site.practice_areas} />}
            <Column title={<p className={type.h6}>Navegação</p>}>
                <ul className={listCls}>
                    <Links items={navigation(site, canBook)} />
                </ul>
            </Column>
            <Column title={<p className={type.h6}>Links</p>}>
                <ul className={listCls}>
                    {site.demo && <li>Termos de Uso</li>}
                    <Links items={[['Política de Privacidade', '/privacidade']]} />
                    {!site.demo && <Links items={[['Portal do Cliente', PORTAL_PATH]]} />}
                </ul>
            </Column>
            <ContactColumn site={site} />
        </div>
    );
}

/** The studio that designed the website of the demo firm. */
function DesignCredit() {
    return (
        <>
            {' '}
            | Design &amp; Desenvolvimento
            <img src={cloverLogo} alt="" className="size-[1.438rem]" />
            Clover Software
        </>
    );
}

type FooterProps = { year: number | string; identity?: PublicIdentity | null; logoUrl?: string | null };

export function SiteFooter({ year, identity, logoUrl }: FooterProps) {
    const site = usePublicSite();
    return (
        <footer
            className={cx(
                type.body,
                'mt-24 rounded-tl-[1rem] bg-navy-deep pt-16 pb-10 text-white [overflow-wrap:anywhere]',
            )}
        >
            <Container className="flex flex-col items-center gap-[3.125rem]">
                <div className="flex max-w-full items-center gap-[0.9375rem]">
                    <SiteBrand logoUrl={logoUrl} large />
                </div>
                {site.enabled && (
                    <>
                        <Line src={footerDivider} className="w-[52.29dvw]" />
                        <FooterColumns site={site} canBook={Boolean(identity)} />
                    </>
                )}
                {identity && (
                    <div className="text-center">
                        <PublicSiteIdentity identity={identity} />
                    </div>
                )}
                <Line src={footerDividerWide} className="w-full" />
                <p className="flex flex-wrap items-center justify-center gap-1 text-center">
                    © {year} {site.demo?.legal_name ?? site.name} - Todos os direitos reservados
                    {site.demo && <DesignCredit />}
                </p>
            </Container>
        </footer>
    );
}
