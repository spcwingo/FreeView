//! FFX file parser
//!
//! Parses ICNET's FFX binary format for filters.

/// FFX filter file structure
#[derive(Debug, Clone)]
pub struct FfxFile {
    /// Filter title
    pub title: String,
    /// Filter category
    pub category: String,
    /// Author name
    pub author: String,
    /// Filter description
    pub description: String,
    /// Core expression (the pixel manipulation logic)
    pub expression: String,
    /// Additional parameters/controls
    pub parameters: Vec<FfxParameter>,
}

#[derive(Debug, Clone)]
pub struct FfxParameter {
    /// Parameter name
    pub name: String,
    /// Parameter type (0=integer, 1=string, 2=float, etc.)
    pub type_id: u8,
    /// Default value
    pub default_value: f64,
    /// Minimum value
    pub min: f64,
    /// Maximum value
    pub max: f64,
}

impl FfxFile {
    /// Parse an FFX binary file
    pub fn parse(data: &[u8]) -> crate::Result<Self> {
        let s = std::str::from_utf8(data)
            .map_err(|e| crate::Error::Decode(format!("FFX parse error: {}", e)))?;
        
        // Find the FFX version marker
        if !s.contains("FFX1.0") {
            return Err(crate::Error::Decode("Invalid FFX format: missing FFX1.0 header".to_string()));
        }
        
        // Parse metadata and expression from the binary format
        let title = next_cstring(data)?;
        let category = next_cstring(data)?;
        let author = next_cstring(data)?;
        let description = next_cstring(data)?;
        
        // Find the expression section - look for 'p' marker or use raw bytes
        let expression_start = if let Some(pos) = data.iter().position(|&b| b == b'p') {
            pos
        } else {
            // Try to find the expression in the string
            return Err(crate::Error::Decode("Invalid FFX format: no expression found".to_string()));
        };
        
        // Extract expression - look for null-terminated expression
        let mut expr_bytes = Vec::new();
        for &b in &data[expression_start..] {
            if b == 0 {
                break;
            }
            expr_bytes.push(b);
        }
        
        let expression = String::from_utf8_lossy(&expr_bytes).to_string();
        
        Ok(Self {
            title,
            category,
            author,
            description,
            expression,
            parameters: Vec::new(),
        })
    }
}

fn next_cstring(data: &[u8]) -> crate::Result<String> {
    // The FFX format stores strings as:
    // 4 bytes: length marker
    // 4 bytes: "FFX1" or similar
    // string content
    // null-terminated
    
    if data.len() < 20 {
        return Ok(String::new());
    }
    
    // Look for patterns in the binary
    let mut strings = Vec::new();
    let mut i = 0;
    
    while i < data.len() {
        // Find string-like sections (printable ASCII sequences)
        if data[i].is_ascii_graphic() || data[i] == b' ' || data[i] == b'\n' {
            let start = i;
            while i < data.len() && (data[i].is_ascii_graphic() || data[i] == b' ' || data[i] == b'\n' || data[i] == b'\t') {
                i += 1;
            }
            if i - start > 4 { // Only consider strings longer than 4 chars
                let s = String::from_utf8_lossy(&data[start..i]).to_string();
                // Skip header strings
                if !s.contains("FFX") && !s.contains("Copyright") && !s.contains("http://") && !s.starts_with("Micheal") {
                    strings.push(s.trim().to_string());
                }
            }
        } else {
            i += 1;
        }
    }
    
    // Return the first non-empty string that's likely a title
    if !strings.is_empty() {
        Ok(strings.remove(0))
    } else {
        Ok(String::new())
    }
}

#[cfg(test)]
mod tests {
    // Test placeholder
}