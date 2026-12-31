import UIKit
import WebKit

class ViewController: UIViewController {
    @IBOutlet var webView: WKWebView!

    override func viewDidLoad() {
        super.viewDidLoad()
        guard let value = Bundle.main.object(forInfoDictionaryKey: "SendOrigin") as? String,
              let origin = URL(string: value), origin.scheme == "https",
              origin.host != "send.example.org" else {
            webView.loadHTMLString("Set SendOrigin in Info.plist", baseURL: nil)
            return
        }
        webView.load(URLRequest(url: origin))
    }
}
