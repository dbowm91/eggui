// EggUI MCP Apps sandbox proxy (In-chat UI M004).
//
// Served only by the loopback sandbox origin. The proxy is trusted relative to
// the widget: the widget runs in an inner iframe with an opaque origin and
// `sandbox="allow-scripts"`, so it can never reach this document, the app
// origin, storage, or the network beyond the resource CSP.
//
// The proxy never synthesizes requests. It rejects a top-level load, verifies
// that `window.top` is cross-origin, posts `sandbox-proxy-ready` to the host,
// and relays JSON-RPC between the host page and the inner frame.
(function () {
  "use strict";

  var HOST_META = "eggui-host-origin";
  var PERMISSIONS_META = "eggui-permissions";
  var RESOURCE_META = "eggui-resource-uri";

  function meta(name) {
    var element = document.querySelector('meta[name="' + name + '"]');
    return element ? element.getAttribute("content") || "" : "";
  }

  function fail(message) {
    var root = document.getElementById("eggui-sandbox-root");
    if (root) {
      root.textContent = "";
      var note = document.createElement("p");
      note.setAttribute("role", "alert");
      note.style.fontFamily = "system-ui, sans-serif";
      note.style.fontSize = "13px";
      note.style.padding = "12px";
      note.textContent = message;
      root.appendChild(note);
    }
    // Never post to a host that failed validation.
    window.__egguiSandboxRejected = true;
  }

  var hostOrigin = meta(HOST_META);
  var permissions = meta(PERMISSIONS_META);
  var resourceUri = meta(RESOURCE_META);

  if (!hostOrigin) {
    fail("Sandbox session is missing its host origin.");
    return;
  }
  try {
    if (window.self === window.top) {
      fail("The sandbox must be embedded.");
      return;
    }
  } catch (error) {
    // Accessing `window.top` may itself throw when framed cross-origin, which
    // is the expected state.
  }

  // Self-test: reading a property of the top window must throw when the host
  // origin differs. If it does not, the proxy is not isolated and must refuse
  // to render plugin code.
  var topIsReachable = true;
  try {
    void window.top.alert;
  } catch (error) {
    topIsReachable = false;
  }
  if (topIsReachable) {
    fail("The sandbox is not isolated from its host.");
    return;
  }

  var root = document.getElementById("eggui-sandbox-root");
  if (!root) {
    fail("Sandbox root is missing.");
    return;
  }

  var inner = null;

  function escapeAttribute(value) {
    return String(value)
      .replace(/&/g, "&amp;")
      .replace(/"/g, "&quot;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;");
  }

  function domainList(value) {
    if (!Array.isArray(value)) {
      return [];
    }
    var domains = [];
    for (var index = 0; index < value.length && domains.length < 8; index += 1) {
      if (typeof value[index] === "string" && value[index]) {
        domains.push(value[index]);
      }
    }
    return domains;
  }

  // The host sends the resource CSP descriptor
  // ({connectDomains, resourceDomains, frameDomains}); a prebuilt policy string
  // is also accepted. The inner document is opaque-origin, so its policy never
  // relies on 'self' and deliberately omits frame-ancestors.
  function innerCsp(descriptor) {
    if (typeof descriptor === "string" && descriptor) {
      return descriptor;
    }
    if (!descriptor || typeof descriptor !== "object") {
      return "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; connect-src 'none'; frame-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'";
    }
    var resources = domainList(descriptor.resourceDomains);
    var connects = domainList(descriptor.connectDomains);
    var frames = domainList(descriptor.frameDomains);
    var resourceSuffix = resources.length ? " " + resources.join(" ") : "";
    return (
      "default-src 'none';" +
      " script-src 'unsafe-inline'" +
      resourceSuffix +
      ";" +
      " style-src 'unsafe-inline'" +
      resourceSuffix +
      ";" +
      " img-src data:" +
      resourceSuffix +
      ";" +
      " font-src" +
      (resources.length ? " " + resources.join(" ") : " 'none'") +
      ";" +
      " media-src data:" +
      resourceSuffix +
      ";" +
      " connect-src" +
      (connects.length ? " " + connects.join(" ") : " 'none'") +
      ";" +
      " frame-src " +
      (frames.length ? frames.join(" ") : "'none'") +
      ";" +
      " object-src 'none'; base-uri 'none'; form-action 'none'"
    );
  }

  function injectCsp(html, policy) {
    var source = String(html == null ? "" : html);
    var metaTag =
      '<meta http-equiv="Content-Security-Policy" content="' +
      escapeAttribute(policy) +
      '">';
    var head = /<head(\s[^>]*)?>/i.exec(source);
    if (head) {
      var headEnd = head.index + head[0].length;
      return source.slice(0, headEnd) + metaTag + source.slice(headEnd);
    }
    var htmlOpen = /<html(\s[^>]*)?>/i.exec(source);
    if (htmlOpen) {
      var htmlEnd = htmlOpen.index + htmlOpen[0].length;
      return (
        source.slice(0, htmlEnd) +
        "<head>" +
        metaTag +
        "</head>" +
        source.slice(htmlEnd)
      );
    }
    return (
      "<!doctype html><html><head>" +
      metaTag +
      "</head><body>" +
      source +
      "</body></html>"
    );
  }

  function destroyInner() {
    if (inner && inner.parentNode) {
      inner.parentNode.removeChild(inner);
    }
    inner = null;
  }

  function createInner(payload) {
    var html = payload && typeof payload.html === "string" ? payload.html : "";
    if (!html) {
      fail("The widget resource is empty.");
      return;
    }
    var policy = innerCsp(payload ? payload.csp : null);
    destroyInner();
    var frame = document.createElement("iframe");
    // No allow-same-origin, forms, popups, modals, top-navigation, or
    // downloads. The inner origin is opaque, so messages are matched by
    // `event.source` instead of `event.origin`.
    frame.setAttribute("sandbox", "allow-scripts");
    frame.setAttribute("title", "Plugin widget");
    frame.setAttribute(
      "style",
      "width:100%;border:0;display:block;background:transparent;color-scheme:light dark",
    );
    frame.srcdoc = injectCsp(html, policy);
    inner = frame;
    root.appendChild(frame);
  }

  function forwardToHost(data) {
    try {
      window.parent.postMessage(data, hostOrigin);
    } catch (error) {
      // A structured-clone failure is not recoverable inside the proxy.
    }
  }

  function forwardToInner(data) {
    if (!inner || !inner.contentWindow) {
      return;
    }
    try {
      inner.contentWindow.postMessage(data, "*");
    } catch (error) {
      // Ignore a widget frame that went away between the check and the post.
    }
  }

  function onHostMessage(data) {
    if (!data || typeof data !== "object") {
      return;
    }
    if (data.method === "ui/notifications/sandbox-resource-ready") {
      createInner(data.params);
      return;
    }
    if (data.method === "ui/resource-teardown") {
      destroyInner();
      return;
    }
    forwardToInner(data);
  }

  window.addEventListener("message", function (event) {
    if (event.source === window.parent) {
      if (event.origin !== hostOrigin) {
        return;
      }
      onHostMessage(event.data);
      return;
    }
    if (inner && event.source === inner.contentWindow) {
      // The inner frame's origin is `null` because it is sandboxed without
      // allow-same-origin; validating by source is the only available check.
      forwardToHost(event.data);
    }
  });

  try {
    window.parent.postMessage(
      {
        jsonrpc: "2.0",
        method: "ui/notifications/sandbox-proxy-ready",
        params: {
          resourceUri: resourceUri,
          permissions: permissions ? permissions.split(",") : [],
        },
      },
      hostOrigin,
    );
  } catch (error) {
    fail("The sandbox could not reach its host.");
  }
})();
