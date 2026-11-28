/// Simple login page template
pub const LOGIN_PAGE: &str = r#"<!DOCTYPE html>
<html lang="zh-CN">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>Admin Login - Multihop</title>
    <style>
        * { margin: 0; padding: 0; box-sizing: border-box; }
        body {
            font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
            background: #f5f5f5;
            display: flex;
            justify-content: center;
            align-items: center;
            min-height: 100vh;
        }
        .login-container {
            background: white;
            padding: 2rem;
            border-radius: 8px;
            box-shadow: 0 2px 10px rgba(0,0,0,0.1);
            width: 100%;
            max-width: 400px;
        }
        h1 {
            font-size: 1.5rem;
            margin-bottom: 1.5rem;
            color: #333;
            text-align: center;
        }
        form {
            display: flex;
            flex-direction: column;
            gap: 1rem;
        }
        label {
            font-size: 0.875rem;
            font-weight: 500;
            color: #555;
            margin-bottom: 0.25rem;
        }
        input {
            padding: 0.75rem;
            border: 1px solid #ddd;
            border-radius: 4px;
            font-size: 1rem;
        }
        input:focus {
            outline: none;
            border-color: #4a90e2;
        }
        button {
            padding: 0.75rem;
            background: #4a90e2;
            color: white;
            border: none;
            border-radius: 4px;
            font-size: 1rem;
            font-weight: 500;
            cursor: pointer;
            transition: background 0.2s;
        }
        button:hover {
            background: #357abd;
        }
    </style>
</head>
<body>
    <div class="login-container">
        <h1>Multihop Admin</h1>
        <form method="post" action="/admin/login">
            <div>
                <label for="username">Username</label>
                <input type="text" id="username" name="username" required autofocus>
            </div>
            <div>
                <label for="password">Password</label>
                <input type="password" id="password" name="password" required>
            </div>
            <button type="submit">Login</button>
        </form>
    </div>
</body>
</html>"#;

/// Simple dashboard page
pub fn dashboard_page() -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="zh-CN">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>Dashboard - Multihop Admin</title>
    <style>
        * {{ margin: 0; padding: 0; box-sizing: border-box; }}
        body {{
            font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
            background: #f5f5f5;
        }}
        .header {{
            background: white;
            padding: 1rem 2rem;
            box-shadow: 0 2px 4px rgba(0,0,0,0.1);
            display: flex;
            justify-content: space-between;
            align-items: center;
        }}
        .header h1 {{
            font-size: 1.25rem;
            color: #333;
        }}
        .logout-form {{
            display: inline;
        }}
        .logout-btn {{
            padding: 0.5rem 1rem;
            background: #e74c3c;
            color: white;
            border: none;
            border-radius: 4px;
            font-size: 0.875rem;
            cursor: pointer;
        }}
        .logout-btn:hover {{
            background: #c0392b;
        }}
        .container {{
            max-width: 1200px;
            margin: 2rem auto;
            padding: 0 1rem;
        }}
        .nav {{
            background: white;
            border-radius: 8px;
            padding: 1rem;
            margin-bottom: 2rem;
        }}
        .nav-list {{
            list-style: none;
            display: flex;
            gap: 2rem;
            flex-wrap: wrap;
        }}
        .nav-list a {{
            color: #4a90e2;
            text-decoration: none;
            font-weight: 500;
        }}
        .nav-list a:hover {{
            text-decoration: underline;
        }}
        .section {{
            background: white;
            border-radius: 8px;
            padding: 1.5rem;
            margin-bottom: 1.5rem;
        }}
        .section h2 {{
            font-size: 1.25rem;
            margin-bottom: 1rem;
            color: #333;
        }}
        .section p {{
            color: #666;
            line-height: 1.6;
        }}
        .api-info {{
            background: #f8f9fa;
            padding: 1rem;
            border-radius: 4px;
            margin-top: 1rem;
            font-family: monospace;
            font-size: 0.875rem;
        }}
    </style>
</head>
<body>
    <div class="header">
        <h1>Multihop Admin Dashboard</h1>
        <form class="logout-form" method="post" action="/admin/logout">
            <button type="submit" class="logout-btn">Logout</button>
        </form>
    </div>

    <div class="container">
        <div class="nav">
            <ul class="nav-list">
                <li><a href="{}domains">Domain Pools</a></li>
                <li><a href="{}urls">URLs</a></li>
                <li><a href="{}categories">Categories</a></li>
                <li><a href="{}switches">Global Switches</a></li>
            </ul>
        </div>

        <div class="section" id="domains">
            <h2>Domain Pools</h2>
            <p>Manage entry, transit, and exit domain pools.</p>
            <div class="api-info">
                POST /admin/api/domains - Add single domain<br>
                POST /admin/api/domains/batch - Batch add domains<br>
                DELETE /admin/api/domains - Delete domains<br>
                GET /admin/api/domains?pool=entry - List domains by pool
            </div>
        </div>

        <div class="section" id="urls">
            <h2>URLs</h2>
            <p>Manage short URLs with transit layers and exit modes.</p>
            <div class="api-info">
                POST /admin/api/urls - Create URL<br>
                GET /admin/api/urls - List all URLs<br>
                DELETE /admin/api/urls/:id - Delete URL
            </div>
        </div>

        <div class="section" id="categories">
            <h2>Categories</h2>
            <p>Manage URL categories (many-to-many).</p>
            <div class="api-info">
                POST /admin/api/categories - Create category<br>
                GET /admin/api/categories - List all categories
            </div>
        </div>

        <div class="section" id="switches">
            <h2>Global Switches</h2>
            <p>Control dispatch, transit page, and exit page switches.</p>
            <div class="api-info">
                GET /admin/api/switches - Get current switches<br>
                PUT /admin/api/switches - Update switches
            </div>
        </div>
    </div>
</body>
</html>"#,
        "#", "#", "#", "#"
    )
}
