import { usePublicSite } from './publicSite';
import { Button, Container, cx, type } from './ui';

/** Navy call-to-action band (Figma component "Pqq") with the closing texts of the demo firm. Other firms have none. */
export function ClosingBand() {
    const { demo } = usePublicSite();
    if (!demo) return null;
    return (
        <section className="rounded-b-[1rem] bg-navy py-[clamp(3rem,7dvw,5rem)] text-center text-white lg:py-[5.365dvw]">
            <Container className="flex flex-col items-center gap-[clamp(2rem,4.167dvw,5rem)]">
                <div className="flex flex-col items-center gap-[clamp(1.5rem,2.604dvw,3.125rem)]">
                    <h2 className={type.h1}>{demo.closing_title}</h2>
                    <p className={cx(type.body, 'max-w-prose lg:max-w-[55.313dvw] lg:leading-[1.28]')}>
                        {demo.team_intro}
                    </p>
                </div>
                <Button href="/contato" className="lg:px-[1.042dvw] lg:py-[max(0.5rem,0.521dvw)]">
                    Entre em Contato
                </Button>
            </Container>
        </section>
    );
}
