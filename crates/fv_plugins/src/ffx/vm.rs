//! FFX Expression Virtual Machine
//!
//! Interprets FFX filter expressions for pixel manipulation.


/// FFX Virtual Machine for evaluating filter expressions
pub struct FfxVm {
    input: Vec<u8>,
    output: Vec<u8>,
    width: i32,
    height: i32,
    controls: [i32; 8],
    seed: u64,
    rand_state: u64,
    position: (i32, i32),
    current_pixel: (u8, u8, u8, u8),
}

impl FfxVm {
    pub fn new() -> Self {
        Self {
            input: Vec::new(),
            output: Vec::new(),
            width: 0,
            height: 0,
            controls: [0; 8],
            seed: 0,
            rand_state: 0,
            position: (0, 0),
            current_pixel: (0, 0, 0, 0),
        }
    }
    
    /// Set the input image data
    pub fn set_input(&mut self, data: &[u8], width: i32, height: i32) {
        self.input = data.to_vec();
        self.width = width;
        self.height = height;
        self.output = vec![255; data.len()];
    }
    
    /// Get the output image data
    pub fn get_output(&self) -> &[u8] {
        &self.output
    }
    
    /// Set the 8 control values (mapped to ctl(0)-ctl(7))
    pub fn set_controls(&mut self, controls: [i32; 8]) {
        self.controls = controls;
    }
    
    /// Set the random seed for deterministic effects
    pub fn set_seed(&mut self, seed: u64) {
        self.seed = seed;
        self.rand_state = seed;
    }
    
    /// Evaluate an FFX expression
    pub fn eval(&mut self, expression: &str) -> crate::Result<Vec<u8>> {
        // Parse the expression to extract R/G/B/A sections
        let sections = self.parse_expression(expression);
        
        // Process each pixel
        for y in 0..self.height {
            for x in 0..self.width {
                self.position = (x, y);
                let idx = ((y * self.width + x) * 4) as usize;
                
                if idx + 3 < self.input.len() {
                    self.current_pixel = (
                        self.input[idx],
                        self.input[idx + 1],
                        self.input[idx + 2],
                        self.input[idx + 3],
                    );
                }
                
                // Evaluate each channel
                let (r, g, b, a) = (
                    self.eval_expr(&sections.r)?,
                    self.eval_expr(&sections.g)?,
                    self.eval_expr(&sections.b)?,
                    self.eval_expr(&sections.a)?,
                );
                
                let out_idx = idx;
                if out_idx + 3 < self.output.len() {
                    self.output[out_idx] = r.clamp(0.0, 255.0) as u8;
                    self.output[out_idx + 1] = g.clamp(0.0, 255.0) as u8;
                    self.output[out_idx + 2] = b.clamp(0.0, 255.0) as u8;
                    self.output[out_idx + 3] = a.clamp(0.0, 255.0) as u8;
                }
            }
        }
        
        Ok(self.output.clone())
    }
    
    fn parse_expression(&self, expression: &str) -> FfxSections {
        // Parse expression like: "R: expr; G: expr; B: expr; A: expr"
        let mut r_expr = String::new();
        let mut g_expr = String::new();
        let mut b_expr = String::new();
        let mut a_expr = String::new();
        
        let parts: Vec<&str> = expression.split(';').collect();
        for part in parts {
            let part = part.trim();
            if let Some(expr) = part.strip_prefix("R:") {
                r_expr = expr.trim().to_string();
            } else if let Some(expr) = part.strip_prefix("G:") {
                g_expr = expr.trim().to_string();
            } else if let Some(expr) = part.strip_prefix("B:") {
                b_expr = expr.trim().to_string();
            } else if let Some(expr) = part.strip_prefix("A:") {
                a_expr = expr.trim().to_string();
            }
        }
        
        // Preserve original values if no expression given
        if r_expr.is_empty() { r_expr = "r".to_string(); }
        if g_expr.is_empty() { g_expr = "g".to_string(); }
        if b_expr.is_empty() { b_expr = "b".to_string(); }
        if a_expr.is_empty() { a_expr = "a".to_string(); }
        
        FfxSections { r: r_expr, g: g_expr, b: b_expr, a: a_expr }
    }
    
    fn eval_expr(&mut self, expr: &str) -> crate::Result<f64> {
        let expr = expr.trim();
        
        // Simple expression evaluation
        // Handle variables: r, g, b, a, x, y, i, p, etc.
        // Handle functions: ctl(n), val(c, min, max), scl(val, min, max), etc.
        
        match expr {
            "r" => Ok(self.current_pixel.0 as f64),
            "g" => Ok(self.current_pixel.1 as f64),
            "b" => Ok(self.current_pixel.2 as f64),
            "a" => Ok(self.current_pixel.3 as f64),
            "x" => Ok(self.position.0 as f64),
            "y" => Ok(self.position.1 as f64),
            "i" => {
                // Intensity (average brightness)
                Ok((self.current_pixel.0 as f64 + self.current_pixel.1 as f64 + self.current_pixel.2 as f64) / 3.0)
            }
            "p" => {
                // Pixel value (like i)
                Ok((self.current_pixel.0 as f64 + self.current_pixel.1 as f64 + self.current_pixel.2 as f64) / 3.0)
            }
            "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" => {
                Ok(expr.parse().unwrap_or(0.0))
            }
            
            // Handle ctl(n) - control value
            expr if expr.starts_with("ctl(") && expr.ends_with(')') => {
                let inner = &expr[4..expr.len()-1];
                let n: usize = inner.trim().parse().unwrap_or(0);
                if n < 8 { Ok(self.controls[n] as f64) } else { Ok(0.0) }
            }
            
            // Handle val(c, min, max) - value clamped to range
            expr if expr.starts_with("val(") && expr.ends_with(')') => {
                let inner = &expr[4..expr.len()-1];
                let parts: Vec<&str> = inner.split(',').collect();
                if parts.len() == 3 {
                    let c: usize = parts[0].trim().parse().unwrap_or(0);
                    let min: f64 = parts[1].trim().parse().unwrap_or(0.0);
                    let max: f64 = parts[2].trim().parse().unwrap_or(255.0);
                    let val = match c {
                        0 => self.current_pixel.0,
                        1 => self.current_pixel.1,
                        2 => self.current_pixel.2,
                        3 => self.current_pixel.3,
                        _ => 0,
                    };
                    Ok((val as f64).clamp(min, max))
                } else { Ok(0.0) }
            }
            
            // Handle scl(val, min, max) - scale to 0-255
            expr if expr.starts_with("scl(") && expr.ends_with(')') => {
                let inner = &expr[4..expr.len()-1];
                let parts: Vec<&str> = inner.split(',').collect();
                if parts.len() >= 3 {
                    let val: f64 = parts[0].trim().parse().unwrap_or(0.0);
                    let min: f64 = parts[1].trim().parse().unwrap_or(0.0);
                    let max: f64 = parts[2].trim().split(',').next().unwrap_or("255").parse().unwrap_or(255.0);
                    Ok(val * (max - min) / 255.0 + min)
                } else { Ok(0.0) }
            }
            
            // Handle conditional: (condition)?true:false
            expr if expr.contains(")?") && expr.contains(':') => {
                self.eval_ternary(expr)
            }
            
            // Handle addition/subtraction
            expr if expr.contains('+') => {
                let eq_pos = expr.find('+').unwrap();
                let left = &expr[..eq_pos];
                let right = &expr[eq_pos+1..];
                Ok(self.eval_expr(left)? + self.eval_expr(right)?)
            }
            expr if expr.contains('-') => {
                // Check if it's a negative number or subtraction
                let first_char = expr.chars().next().unwrap_or('0');
                if first_char == '-' {
                    // It's a negative number
                    Ok(-self.eval_expr(&expr[1..])?)
                } else if let Some(eq_pos) = expr.find('-') {
                    let left = &expr[..eq_pos];
                    let right = &expr[eq_pos+1..];
                    Ok(self.eval_expr(left)? - self.eval_expr(right)?)
                } else {
                    Ok(0.0)
                }
            }
            
            // Handle division
            expr if expr.contains('/') => {
                if let Some(eq_pos) = expr.find('/') {
                    let left = &expr[..eq_pos];
                    let right = &expr[eq_pos+1..];
                    let denom = self.eval_expr(right)?;
                    if denom.abs() < 0.001 { Ok(0.0) } else { Ok(self.eval_expr(left)? / denom) }
                } else {
                    Ok(0.0)
                }
            }
            
            // Handle multiplication
            expr if expr.contains('*') && !expr.contains("'") => {
                if let Some(eq_pos) = expr.find('*') {
                    let left = &expr[..eq_pos];
                    let right = &expr[eq_pos+1..];
                    Ok(self.eval_expr(left)? * self.eval_expr(right)?)
                } else {
                    Ok(0.0)
                }
            }
            
            // Hex colors like $FF
            expr if expr.starts_with('$') && expr.len() == 3 => {
                Ok(i32::from_str_radix(&expr[1..], 16).unwrap_or(0) as f64)
            }
            
            // Numbers
            _ => {
                if let Ok(n) = expr.parse::<f64>() {
                    Ok(n)
                } else {
                    Ok(0.0)
                }
            }
        }
    }
    
    fn eval_ternary(&mut self, expr: &str) -> crate::Result<f64> {
        // Parse (condition)?true:false
        let cond_end = expr.find(')').ok_or_else(|| crate::Error::Decode("Invalid ternary expression".to_string()))?;
        let condition = &expr[1..cond_end];
        
        let rest = &expr[cond_end+1..];
        let sep = rest.find(':').ok_or_else(|| crate::Error::Decode("Invalid ternary expression".to_string()))?;
        let true_expr = &rest[1..sep];
        let false_expr = &rest[sep+1..];
        
        let cond_val = self.eval_expr(condition)?;
        
        if cond_val != 0.0 {
            self.eval_expr(true_expr)
        } else {
            self.eval_expr(false_expr)
        }
    }
}

impl Default for FfxVm {
    fn default() -> Self {
        Self::new()
    }
}

struct FfxSections {
    r: String,
    g: String,
    b: String,
    a: String,
}