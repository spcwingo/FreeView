//! FFX Expression Virtual Machine
//!
//! Interprets FFX filter expressions for pixel manipulation.

use std::f64::consts::PI;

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
    #[allow(dead_code)]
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
        
        // Handle functions first
        if let Some(result) = self.try_functions(expr) {
            return result;
        }
        
        // Simple expression evaluation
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
            "C" => Ok(self.current_pixel.0 as f64), // Cyan/Red
            "M" => Ok(self.current_pixel.1 as f64), // Magenta/Green
            "Z" => Ok(self.current_pixel.2 as f64), // Yellow/Blue (Z is alternative for B)
            "S" => Ok(0.0), // Saturation placeholder
            "V" => Ok([self.current_pixel.0, self.current_pixel.1, self.current_pixel.2].iter().copied().max().unwrap_or(0) as f64), // Value
            "L" => Ok((self.current_pixel.0 as f64 + self.current_pixel.1 as f64 + self.current_pixel.2 as f64) / 3.0), // Lightness
            
            "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" => {
                Ok(expr.parse().unwrap_or(0.0))
            }
            
            // Handle addition/subtraction
            expr if expr.contains('+') => {
                let eq_pos = expr.find('+').unwrap();
                let left = &expr[..eq_pos];
                let right = &expr[eq_pos+1..];
                Ok(self.eval_expr(left)? + self.eval_expr(right)?)
            }
            expr if expr.contains('-') => {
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
    
    #[allow(clippy::collapsible_if, clippy::manual_strip)]
    fn try_functions(&mut self, expr: &str) -> Option<crate::Result<f64>> {
        // Handle rad() - degrees to radians
        if let Some(inner) = expr.strip_prefix("rad(") {
            if let Some(stripped) = inner.strip_suffix(')') {
                let angle: f64 = stripped.trim().parse().unwrap_or(0.0);
                return Some(Ok(angle * PI / 180.0));
            }
        }
        
        // Handle deg() - radians to degrees
        if let Some(inner) = expr.strip_prefix("deg(") {
            if let Some(stripped) = inner.strip_suffix(')') {
                let angle: f64 = stripped.trim().parse().unwrap_or(0.0);
                return Some(Ok(angle * 180.0 / PI));
            }
        }
        
        // Handle get(n) - get control value
        if let Some(inner) = expr.strip_prefix("get(") {
            if let Some(stripped) = inner.strip_suffix(')') {
                let n: usize = stripped.trim().parse().unwrap_or(0);
                return Some(Ok(self.controls.get(n).copied().unwrap_or(0) as f64));
            }
        }
        
        // Handle put(val, channel) - put value in channel
        if let Some(inner) = expr.strip_prefix("put(") {
            if let Some(stripped) = inner.strip_suffix(')') {
                let content = stripped;
                let parts: Vec<&str> = content.split(',').collect();
                if parts.len() == 2 {
                    let val: f64 = parts[0].trim().parse().unwrap_or(0.0);
                    let _: usize = parts[1].trim().parse().unwrap_or(0);
                    return Some(Ok(val));
                }
            }
        }
        
        // Handle val(c, min, max) - value clamped to range
        if let Some(inner) = expr.strip_prefix("val(") {
            if let Some(stripped) = inner.strip_suffix(')') {
                let content = stripped;
                let parts: Vec<&str> = content.split(',').collect();
                if parts.len() == 3 {
                    let c: usize = parts[0].trim().parse().unwrap_or(0);
                    let min: f64 = parts[1].trim().parse().unwrap_or(0.0);
                    let max: f64 = parts[2].trim().parse().unwrap_or(255.0);
                    let pixel_val = match c {
                        0 => self.current_pixel.0,
                        1 => self.current_pixel.1,
                        2 => self.current_pixel.2,
                        3 => self.current_pixel.3,
                        _ => 0,
                    };
                    return Some(Ok((pixel_val as f64).clamp(min, max)));
                }
            }
        }
        
        // Handle scl(val, min, max) - scale to 0-255
        if let Some(inner) = expr.strip_prefix("scl(") {
            if let Some(stripped) = inner.strip_suffix(')') {
                let content = stripped;
                let parts: Vec<&str> = content.split(',').collect();
                if parts.len() >= 3 {
                    let val: f64 = parts[0].trim().parse().unwrap_or(0.0);
                    let min: f64 = parts[1].trim().parse().unwrap_or(0.0);
                    let max: f64 = parts[2].trim().split(',').next().unwrap_or("255").parse().unwrap_or(255.0);
                    return Some(Ok(val * (max - min) / 255.0 + min));
                }
            }
        }
        
        // Handle ctl(n) - control value
        if let Some(inner) = expr.strip_prefix("ctl(") {
            if let Some(stripped) = inner.strip_suffix(')') {
                let n: usize = stripped.trim().parse().unwrap_or(0);
                return Some(Ok(self.controls.get(n).copied().unwrap_or(0) as f64));
            }
        }
        
        // Handle min() - minimum
        if let Some(inner) = expr.strip_prefix("min(") {
            if let Some(stripped) = inner.strip_suffix(')') {
                let content = stripped;
                let args: Vec<&str> = content.split(',').collect();
                if args.len() == 2 {
                    let a: f64 = args[0].trim().parse().unwrap_or(0.0);
                    let b: f64 = args[1].trim().parse().unwrap_or(0.0);
                    return Some(Ok(a.min(b)));
                }
            }
        }
        
        // Handle max() - maximum
        if let Some(inner) = expr.strip_prefix("max(") {
            if let Some(stripped) = inner.strip_suffix(')') {
                let content = stripped;
                let args: Vec<&str> = content.split(',').collect();
                if args.len() == 2 {
                    let a: f64 = args[0].trim().parse().unwrap_or(0.0);
                    let b: f64 = args[1].trim().parse().unwrap_or(0.0);
                    return Some(Ok(a.max(b)));
                }
            }
        }
        
        // Handle hmin() - histogram minimum
        if let Some(inner) = expr.strip_prefix("hmin(") {
            if let Some(stripped) = inner.strip_suffix(')') {
                let c: usize = stripped.trim().parse().unwrap_or(0);
                let val = match c {
                    0 => self.current_pixel.0 as f64,
                    1 => self.current_pixel.1 as f64,
                    2 => self.current_pixel.2 as f64,
                    _ => 0.0,
                };
                return Some(Ok(val));
            }
        }
        
        // Handle hmax() - histogram maximum
        if let Some(inner) = expr.strip_prefix("hmax(") {
            if let Some(stripped) = inner.strip_suffix(')') {
                let c: usize = stripped.trim().parse().unwrap_or(0);
                let val = match c {
                    0 => self.current_pixel.0 as f64,
                    1 => self.current_pixel.1 as f64,
                    2 => self.current_pixel.2 as f64,
                    _ => 0.0,
                };
                return Some(Ok(val));
            }
        }
        
        // Handle mix(val1, val2, ratio) - interpolate between two values
        if let Some(inner) = expr.strip_prefix("mix(") {
            if let Some(stripped) = inner.strip_suffix(')') {
                let content = stripped;
                let args: Vec<&str> = content.split(',').collect();
                if args.len() == 3 {
                    let v1: f64 = args[0].trim().parse().unwrap_or(0.0);
                    let v2: f64 = args[1].trim().parse().unwrap_or(0.0);
                    let ratio: f64 = args[2].trim().parse().unwrap_or(0.5);
                    let ratio = ratio.clamp(0.0, 1.0);
                    return Some(Ok(v1 * (1.0 - ratio) + v2 * ratio));
                }
            }
        }
        
        // Handle colorspace(n) - color space conversion
        if let Some(inner) = expr.strip_prefix("colorspace(") {
            if let Some(stripped) = inner.strip_suffix(')') {
                let cspace: usize = stripped.trim().parse().unwrap_or(0);
                let r = self.current_pixel.0 as f64;
                let g = self.current_pixel.1 as f64;
                let b = self.current_pixel.2 as f64;
                return Some(Ok(match cspace {
                    0 => r, // same colorspace
                    1 => (r + g + b) / 3.0, // grayscale
                    2 => 0.299 * r + 0.587 * g + 0.114 * b, // luma
                    3 => r.max(g).max(b), // max
                    4 => r.min(g).min(b), // min
                    _ => r,
                }));
            }
        }
        
        // Handle atan2(y, x) - arctangent
        if let Some(inner) = expr.strip_prefix("atan2(") {
            if let Some(stripped) = inner.strip_suffix(')') {
                let content = stripped;
                let args: Vec<&str> = content.split(',').collect();
                if args.len() == 2 {
                    let y: f64 = args[0].trim().parse().unwrap_or(0.0);
                    let x: f64 = args[1].trim().parse().unwrap_or(1.0);
                    return Some(Ok(y.atan2(x)));
                }
            }
        }
        
        // Handle pow(base, exp) - power
        if let Some(inner) = expr.strip_prefix("pow(") {
            if let Some(stripped) = inner.strip_suffix(')') {
                let content = stripped;
                let args: Vec<&str> = content.split(',').collect();
                if args.len() == 2 {
                    let base: f64 = args[0].trim().parse().unwrap_or(0.0);
                    let exp: f64 = args[1].trim().parse().unwrap_or(0.0);
                    return Some(Ok(base.powf(exp)));
                }
            }
        }
        
        // Handle sqrt() - square root
        if let Some(inner) = expr.strip_prefix("sqrt(") {
            if let Some(stripped) = inner.strip_suffix(')') {
                let val: f64 = stripped.trim().parse().unwrap_or(0.0);
                return Some(Ok(val.max(0.0).sqrt()));
            }
        }
        
        // Handle abs() - absolute value
        if let Some(inner) = expr.strip_prefix("abs(") {
            if let Some(stripped) = inner.strip_suffix(')') {
                let val: f64 = stripped.trim().parse().unwrap_or(0.0);
                return Some(Ok(val.abs()));
            }
        }
        
        // Handle rnd() - random value 0-255
        if let Some(inner) = expr.strip_prefix("rnd(") {
            if let Some(_stripped) = inner.strip_suffix(')') {
                let rand_val = self.rand_state.wrapping_mul(6364136223846793005).wrapping_add(1);
                self.rand_state = rand_val;
                return Some(Ok((rand_val as f64 / u64::MAX as f64) * 255.0));
            }
        }
        
        // Handle sgn() - sign
        if let Some(inner) = expr.strip_prefix("sgn(") {
            if let Some(stripped) = inner.strip_suffix(')') {
                let val: f64 = stripped.trim().parse().unwrap_or(0.0);
                return Some(Ok(val.signum()));
            }
        }
        
        // Handle sin(), cos(), tan() - trigonometric
        if let Some(inner) = expr.strip_prefix("sin(") {
            if let Some(stripped) = inner.strip_suffix(')') {
                let angle: f64 = stripped.trim().parse().unwrap_or(0.0);
                return Some(Ok(angle.sin()));
            }
        }
        if let Some(inner) = expr.strip_prefix("cos(") {
            if let Some(stripped) = inner.strip_suffix(')') {
                let angle: f64 = stripped.trim().parse().unwrap_or(0.0);
                return Some(Ok(angle.cos()));
            }
        }
        if let Some(inner) = expr.strip_prefix("tan(") {
            if let Some(stripped) = inner.strip_suffix(')') {
                let angle: f64 = stripped.trim().parse().unwrap_or(0.0);
                return Some(Ok(angle.tan()));
            }
        }
        
        // Handle log() - natural logarithm
        if let Some(inner) = expr.strip_prefix("log(") {
            if let Some(stripped) = inner.strip_suffix(')') {
                let val: f64 = stripped.trim().parse().unwrap_or(1.0);
                return Some(Ok(val.max(0.001).ln()));
            }
        }
        
        // Handle exp() - exponential
        if let Some(inner) = expr.strip_prefix("exp(") {
            if let Some(stripped) = inner.strip_suffix(')') {
                let val: f64 = stripped.trim().parse().unwrap_or(0.0);
                return Some(Ok(val.exp()));
            }
        }
        
        // Handle round, floor, ceil
        if let Some(inner) = expr.strip_prefix("round(") {
            if let Some(stripped) = inner.strip_suffix(')') {
                let val: f64 = stripped.trim().parse().unwrap_or(0.0);
                return Some(Ok(val.round()));
            }
        }
        if let Some(inner) = expr.strip_prefix("floor(") {
            if let Some(stripped) = inner.strip_suffix(')') {
                let val: f64 = stripped.trim().parse().unwrap_or(0.0);
                return Some(Ok(val.floor()));
            }
        }
        if let Some(inner) = expr.strip_prefix("ceil(") {
            if let Some(stripped) = inner.strip_suffix(')') {
                let val: f64 = stripped.trim().parse().unwrap_or(0.0);
                return Some(Ok(val.ceil()));
            }
        }
        
        // Handle bit operations - & (and), | (or), ^ (xor), ~ (not)
        // & operator
        if expr.contains('&') && !expr.contains("'") {
            let parts: Vec<&str> = expr.split('&').collect();
            if parts.len() == 2 {
                let a = self.eval_expr(parts[0]).ok()?;
                let b = self.eval_expr(parts[1]).ok()?;
                return Some(Ok((a as i32 & b as i32) as f64));
            }
        }
        
        // | operator
        if expr.contains('|') && !expr.contains("'") {
            let parts: Vec<&str> = expr.split('|').collect();
            if parts.len() == 2 {
                let a = self.eval_expr(parts[0]).ok()?;
                let b = self.eval_expr(parts[1]).ok()?;
                return Some(Ok((a as i32 | b as i32) as f64));
            }
        }
        
        // ^ operator (xor)
        if expr.contains('^') && !expr.contains("'") {
            let parts: Vec<&str> = expr.split('^').collect();
            if parts.len() == 2 {
                let a = self.eval_expr(parts[0]).ok()?;
                let b = self.eval_expr(parts[1]).ok()?;
                return Some(Ok((a as i32 ^ b as i32) as f64));
            }
        }
        
        // ~ operator (not)
        if expr.starts_with('~') {
            let val = self.eval_expr(&expr[1..]).ok()?;
            return Some(Ok((!(val as i32)) as f64));
        }
        
        // Handle ternary: (condition)?true:false
        if let Some(inner) = expr.strip_prefix("(") {
            if let Some(q_pos) = inner.find('?') {
                if let Some(rest) = inner.get(q_pos + 1..) {
                    if let Some(colon_pos) = rest.find(':') {
                        let condition = &inner[..q_pos];
                        let true_expr = &rest[..colon_pos];
                        let false_expr = &rest[colon_pos + 1..];
                        let cond_val = self.eval_expr(condition).ok()?;
                        return if cond_val != 0.0 {
                            Some(self.eval_expr(true_expr))
                        } else {
                            Some(self.eval_expr(false_expr))
                        };
                    }
                }
            }
        }
        
        None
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