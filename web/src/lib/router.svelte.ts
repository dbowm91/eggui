import { parseHash, routePath, type Route } from './routes';

export { parseHash, routePath };
export type { Route };

class Router {
  route = $state<Route>(parseHash(typeof window === 'undefined' ? '' : window.location.hash));
  path = $state(routePath(this.route));
  private initialized = false;

  init() {
    if (this.initialized) return;
    this.initialized = true;
    this.sync();
    window.addEventListener('hashchange', this.sync);
    window.addEventListener('popstate', this.sync);
  }

  dispose() {
    window.removeEventListener('hashchange', this.sync);
    window.removeEventListener('popstate', this.sync);
    this.initialized = false;
  }

  navigate(path: string) {
    const normalized = path.startsWith('/') ? path : `/${path}`;
    if (this.hashFor(normalized) === window.location.hash) {
      this.sync();
      return;
    }
    window.location.hash = normalized;
    // Chat M021: publish the route now, not when the hashchange event
    // arrives. The address bar already holds the new path, so a caller that
    // reads router.route straight after navigating must see the route it
    // asked for. Waiting for the event left the app briefly reading the
    // previous route, and a send in that window used to leave a conversation
    // it had not yet left.
    this.sync();
  }

  private sync = () => {
    const next = parseHash(window.location.hash);
    this.route = next;
    this.path = routePath(next);
    const legacyLibrary = window.location.hash.replace(/^#/, '').split('?')[0] === '/library';
    if (legacyLibrary) {
      // Replace, never push: old Library links keep their asset query without
      // adding a history entry that would send Back to the legacy hash.
      window.history.replaceState(window.history.state, '', `#${this.path}`);
    } else if (!window.location.hash || window.location.hash === '#') {
      window.history.replaceState(null, '', `#${this.path}`);
    }
  };

  private hashFor(path: string): string {
    return path === '/chat' ? '#/chat' : `#${path}`;
  }
}

export const router = new Router();
