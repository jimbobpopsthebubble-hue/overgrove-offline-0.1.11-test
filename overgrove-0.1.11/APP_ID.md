# The Microsoft app ID

The one thing missing before players can sign in. It is not a secret, and no "client secret" is needed.

## 1. Make the ID
1. Open [entra.microsoft.com](https://entra.microsoft.com) and sign in. Microsoft asks for an Azure account with an active subscription; [the free one](https://azure.microsoft.com/pricing/purchase-options/azure-account) works.
2. Go to **Entra ID > App registrations > New registration**.
3. Name it **Overgrove**. Players see this name when they sign in.
4. Under **Supported account types**, choose **Personal accounts only**.
5. Leave **Redirect URI** empty and click **Register**.
6. Copy the **Application (client) ID**.
7. Open **Authentication**, turn on **Allow public client flows**, and save.

## 2. Ask Mojang to allow it
Send the ID through Mojang's [review form](https://aka.ms/mce-reviewappid). Until it is approved, sign-in is refused with error 403.

## 3. Put it in Overgrove
In `src/config.rs`:

```rust
pub const MICROSOFT_APP: &str = "your-id-here";
```

Build with `cargo build --release`, then try signing in, playing, changing a skin and a cape, and adding an offline account.
