import { InnerHero } from '../../components/site/InnerHero';
import { PORTAL_PATH, usePublicSite } from '../../components/site/publicSite';
import { Button, Container, cx, type } from '../../components/site/ui';
import SiteLayout from '../../layouts/SiteLayout';

export default function Clients() {
    const { name } = usePublicSite();
    return (
        <SiteLayout title="Clientes" description={`Acesso dos clientes de ${name} ao Portal do Cliente.`}>
            <InnerHero
                title="Portal do Cliente"
                current="clientes"
                text="Área reservada aos clientes do escritório, com acesso por um código enviado ao e-mail cadastrado."
            />
            <section className="pt-[clamp(3rem,8dvw,5rem)]">
                <Container className="flex flex-col items-center gap-8 text-center">
                    <h2 className={cx(type.h4, 'text-ink-strong')}>Acesse seus processos e documentos</h2>
                    <p className={cx(type.body, 'max-w-prose')}>
                        O acesso é liberado pelo escritório. Se você é cliente e ainda não tem acesso, peça à equipe.
                    </p>
                    <Button href={PORTAL_PATH}>Entrar no Portal do Cliente</Button>
                </Container>
            </section>
        </SiteLayout>
    );
}
