pub fn resolve_names(request: &str, available_names: &[String]) -> Vec<String> {
    let request = request.to_lowercase();
    available_names
        .iter()
        .filter(|name| request.contains(&name.to_lowercase()))
        .cloned()
        .collect()
}
