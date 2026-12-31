// Only this local adapter is part of the initial app. The renderer and its
// network requests are deferred until the expanded route is in view.
const screenSize = matchMedia('(min-width: 320px) and (min-height: 430px)');
const inline = matchMedia('(min-width: 380px)');
const link = navigator.connection;

export function mapAvailable() {
    return screenSize.matches && navigator.onLine && !link?.saveData &&
        !!window.WebGL2RenderingContext && !['slow-2g','2g'].includes(link?.effectiveType);
}

export function mapEnabled() {
    return mapAvailable() && link?.effectiveType !== '3g' &&
        !(link?.downlink < 1 || link?.rtt >= 600);
}

class RouteMap extends HTMLElement {
    connectedCallback() {
        const events = new AbortController();
        this.events = events;
        this.international = this.hasAttribute('data-estimate') ||
            JSON.parse(this.dataset.services || '[]').some(s => s.london || s.athens);
        const observer = new IntersectionObserver(([entry]) => {
            this.visible = entry.isIntersecting;
            this.sync();
        });
        observer.observe(this.parentElement);
        events.signal.addEventListener('abort', () => observer.disconnect());
        for (const [target, event] of [[screenSize, 'change'], [inline, 'change'], [link, 'change'],
                [window, 'online'], [window, 'offline'], [document, 'visibilitychange']]) {
            target?.addEventListener(event, () => this.sync(), {signal: events.signal});
        }
    }

    visit(fragment) {
        this.dataset.visit = fragment;
        this.dispatchEvent(new Event('change', {bubbles: true}));
        delete this.dataset.visit;
    }

    disconnectedCallback() {
        this.events.abort();
        this.stop();
    }

    sync() {
        // On narrow phones keep the small preview text-only. The traveller
        // can still open the full-screen map explicitly.
        if (!this.isConnected || !mapAvailable() || (!inline.matches && !this.closest('.trip-detail-content'))) {
            this.stop();
        } else if (!mapEnabled() && !this.optedIn) {
            if (this.hasAttribute('data-optional')) return;
            this.stop();
            if (this.international) {
                // Roaming can look like 3G even on a fast connection. Keep
                // the sketch small and defer map tiles until explicitly asked.
                const button = document.createElement('button');
                button.type = 'button';
                button.className = 'text-button';
                button.textContent = document.documentElement.lang.split('-')[0] === 'sw'
                    ? 'Onyesha ramani hata mtandao ukiwa polepole' : 'Vis kart på tregt nett';
                button.onclick = () => { this.optedIn = true; this.sync(); };
                this.setAttribute('data-optional','');
                this.append(button);
            }
        } else if (!this.visible || document.hidden) {
            this.dispatchEvent(new Event('maphide'));
            if (!this.hasAttribute('data-ready')) this.stop();
        } else if (!this.job && !this.failed) {
            this.removeAttribute('data-optional');
            this.replaceChildren();
            const job = new AbortController();
            this.job = job;
            // Scrolling past an expanded card should not start a download.
            this.timer = setTimeout(() => this.start(job.signal), 240);
        }
    }

    async start(signal) {
        const timeout = setTimeout(() => {
            this.failed = true;
            this.stop();
        }, 10000);
        signal.addEventListener('abort', () => clearTimeout(timeout));
        try {
            const {drawRoute} = await import('/public/route-layer.js');
            if (signal.aborted) return;
            await drawRoute(this, JSON.parse(this.dataset.route), signal);
            if (signal.aborted) return;
            clearTimeout(timeout);
            this.setAttribute('data-ready', '');
            this.dispatchEvent(new Event('change', {bubbles: true}));
        } catch {
            if (signal.aborted) return;
            this.failed = true;
            this.stop();
        }
    }

    stop() {
        clearTimeout(this.timer);
        this.job?.abort();
        this.job = null;
        this.removeAttribute('data-active');
        this.removeAttribute('data-locating');
        this.removeAttribute('data-optional');
        delete this.dataset.selected;
        this.replaceChildren();
        if (this.hasAttribute('data-ready')) {
            this.removeAttribute('data-ready');
            if (this.isConnected) this.dispatchEvent(new Event('change', {bubbles: true}));
        }
    }
}

customElements.define('kyss-route-map', RouteMap);
