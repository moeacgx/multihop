mod core;
mod plugins;

fn main() {
    println!("Multihop core skeleton");

    // Initialize plugin host
    let plugin_host = plugins::PluginHost::new();

    // Initialize core
    let _core = core::Core::new(plugin_host);

    println!("Core initialized with plugin host");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_core_initialization() {
        let plugin_host = plugins::PluginHost::new();
        let _core = core::Core::new(plugin_host);
    }

    #[test]
    fn test_plugin_host_initialization() {
        let _plugin_host = plugins::PluginHost::new();
    }
}
