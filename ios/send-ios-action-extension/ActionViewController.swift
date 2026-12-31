import UIKit
import WebKit
import UniformTypeIdentifiers

class ActionViewController: UIViewController, WKNavigationDelegate {
    @IBOutlet var webView: WKWebView!
    private var origin: URL?

    override func viewDidLoad() {
        super.viewDidLoad()
        guard let value = Bundle.main.object(forInfoDictionaryKey: "SendOrigin") as? String,
              let url = URL(string: value), url.scheme == "https",
              url.host != "send.example.org" else {
            webView.loadHTMLString("Set SendOrigin in Info.plist", baseURL: nil)
            return
        }
        origin = url
        webView.navigationDelegate = self
        webView.load(URLRequest(url: url))
    }

    func webView(_ view: WKWebView, decidePolicyFor action: WKNavigationAction,
                 decisionHandler: @escaping (WKNavigationActionPolicy) -> Void) {
        guard let url = action.request.url, url.scheme == "https", url.host == origin?.host,
              url.port == origin?.port else { decisionHandler(.cancel); return }
        decisionHandler(.allow)
    }

    func webView(_ view: WKWebView, didFinish navigation: WKNavigation!) {
        guard let item = extensionContext?.inputItems.first as? NSExtensionItem,
              let provider = item.attachments?.first,
              let identifier = provider.registeredTypeIdentifiers.first,
              let type = UTType(identifier) else { return }
        let name = provider.suggestedName ?? ("shared." + (type.preferredFilenameExtension ?? "bin"))
        provider.loadDataRepresentation(forTypeIdentifier: identifier) { [weak self] data, _ in
            guard let data = data else { return }
            DispatchQueue.main.async {
                guard let self = self, let origin = self.origin else { return }
                view.callAsyncJavaScript("""
                  if (location.origin !== expected) return;
                  const input = document.getElementById('files');
                  const parts = new DataTransfer();
                  const bytes = Uint8Array.from(atob(payload), c => c.charCodeAt(0));
                  parts.items.add(new File([bytes], name, {type: mime}));
                  input.files = parts.files;
                  input.dispatchEvent(new Event('change'));
                  """, arguments: ["expected": origin.absoluteString.trimmingCharacters(in: CharacterSet(charactersIn: "/")),
                                    "name": name, "payload": data.base64EncodedString(),
                                    "mime": type.preferredMIMEType ?? "application/octet-stream"],
                  in: nil, in: .page, completionHandler: nil)
            }
        }
    }

    @IBAction func done() {
        extensionContext?.completeRequest(returningItems: [], completionHandler: nil)
    }
}
